import Foundation
import Darwin

enum InlineMediaError: String, Error {
    case domainDenied, badSource, decoderUnavailable, rangeUnsupported
    case network, decode, cancelled, resourceLimit
}

// 所有偏移都是字节。只允许普通 DNS 名，检查原始 authority，避免 URL 解析器先修正输入。
struct InlineLocation {
    let url: URL
    let host: String

    init(_ text: String, allowHost: (String) -> Bool) throws {
        guard Self.clean(text), text.prefix(8).lowercased() == "https://" else {
            throw InlineMediaError.badSource
        }
        let authority = text.dropFirst(8).prefix { $0 != "/" && $0 != "?" }
        let parts = authority.split(separator: ":", omittingEmptySubsequences: false)
        guard parts.count == 1 || (parts.count == 2 && parts[1] == "443") else {
            throw InlineMediaError.domainDenied
        }
        let name = parts[0].lowercased()
        let labels = name.split(separator: ".", omittingEmptySubsequences: false)
        let reserved = ["localhost", "localdomain", "local", "lan", "internal", "home",
                        "corp", "intranet", "private", "onion", "arpa", "test", "invalid", "example"]
        guard name.utf8.count <= 253, labels.count > 1, let last = labels.last,
              last.utf8.count >= 2, last.utf8.allSatisfy({ (97...122).contains($0) }),
              !reserved.contains(String(last)), labels.allSatisfy({ label in
                  (1...63).contains(label.utf8.count) && label.first != "-" && label.last != "-" &&
                  !label.hasPrefix("xn--") && label.utf8.allSatisfy {
                      (97...122).contains($0) || (48...57).contains($0) || $0 == 45
                  }
              }) else { throw InlineMediaError.domainDenied }

        guard let url = URL(string: text), url.absoluteString == text,
              url.scheme?.lowercased() == "https", url.host?.lowercased() == name,
              url.user == nil, url.password == nil, url.fragment == nil,
              url.port == nil || url.port == 443,
              !["m3u", "m3u8", "mpd"].contains(url.pathExtension.lowercased()) else {
            throw InlineMediaError.badSource
        }
        guard allowHost(name) else { throw InlineMediaError.domainDenied }
        self.url = url
        host = name
    }

    private static func clean(_ text: String) -> Bool {
        guard (1...8192).contains(text.utf8.count) else { return false }
        var escape = 0
        for byte in text.utf8 {
            guard (33...126).contains(byte), byte != 92, byte != 35 else { return false }
            if escape > 0 {
                guard (48...57).contains(byte) || (65...70).contains(byte) || (97...102).contains(byte)
                else { return false }
                escape -= 1
            } else if byte == 37 {
                escape = 2
            }
        }
        return escape == 0
    }

    func check(_ actual: URL?, allowHost: (String) -> Bool) throws {
        guard let value = actual?.absoluteString else { throw InlineMediaError.badSource }
        let checked = try InlineLocation(value, allowHost: allowHost)
        guard checked.url.absoluteString == url.absoluteString else { throw InlineMediaError.domainDenied }
    }

    func redirect(_ response: HTTPURLResponse, to target: URL?, hops: Int,
                  allowHost: (String) -> Bool) throws -> InlineLocation {
        try check(response.url, allowHost: allowHost)
        guard hops < 3, [301, 302, 303, 307, 308].contains(response.statusCode),
              let raw = response.value(forHTTPHeaderField: "Location"), Self.clean(raw),
              let target = target else { throw InlineMediaError.badSource }
        let absolute: String
        if raw.hasPrefix("//") {
            absolute = "https:" + raw
        } else if raw.prefix(8).lowercased() == "https://" {
            absolute = raw
        } else {
            guard !raw.prefix(while: { $0 != "/" && $0 != "?" }).contains(":"),
                  let relative = URL(string: raw, relativeTo: url) else {
                throw InlineMediaError.badSource
            }
            absolute = relative.absoluteURL.absoluteString
        }
        let next = try InlineLocation(absolute, allowHost: allowHost)
        guard next.url.absoluteString == target.absoluteString else { throw InlineMediaError.domainDenied }
        return next
    }
}

// 用系统解析器预查每一跳，任何一个答案是内网地址都拒绝。URLSession 独立解析，
// 还要检查它上报的实际对端。两次检查之间无法用 URLSession 锁定 DNS 答案。
enum InlineAddress {
    static func isPublic(_ text: String) -> Bool {
        var bytes = [UInt8](repeating: 0, count: 16)
        if inet_pton(AF_INET, text, &bytes) == 1 { return publicV4(bytes[0], bytes[1], bytes[2]) }
        guard inet_pton(AF_INET6, text, &bytes) == 1 else { return false }
        let mapped = bytes.prefix(10).allSatisfy { $0 == 0 } && bytes[10] == 255 && bytes[11] == 255
        let nat64 = bytes.starts(with: [0, 0x64, 0xff, 0x9b]) && bytes[4..<12].allSatisfy { $0 == 0 }
        if mapped || nat64 { return publicV4(bytes[12], bytes[13], bytes[14]) }
        guard bytes[0] & 0xe0 == 0x20 else { return false }
        return !bytes.starts(with: [0x20, 0x02]) &&
            !bytes.starts(with: [0x20, 0x01, 0x0d, 0xb8]) &&
            !(bytes.starts(with: [0x20, 0x01]) && bytes[2] < 2) &&
            !(bytes.starts(with: [0x3f, 0xff]) && bytes[2] < 16)
    }

    private static func publicV4(_ a: UInt8, _ b: UInt8, _ c: UInt8) -> Bool {
        switch (a, b, c) {
        case (0, _, _), (10, _, _), (100, 64...127, _), (127, _, _), (169, 254, _),
             (172, 16...31, _), (192, 0, 0), (192, 0, 2), (192, 88, 99), (192, 168, _),
             (198, 18...19, _), (198, 51, 100), (203, 0, 113), (224...255, _, _):
            return false
        default:
            return true
        }
    }

    static func resolve(_ host: String) -> InlineMediaError? {
        var result: UnsafeMutablePointer<addrinfo>?
        guard getaddrinfo(host, nil, nil, &result) == 0, let first = result else { return .network }
        defer { freeaddrinfo(first) }
        var buffer = [CChar](repeating: 0, count: Int(NI_MAXHOST))
        let capacity = socklen_t(buffer.count)
        var next = result
        while let item = next?.pointee {
            guard getnameinfo(item.ai_addr, item.ai_addrlen, &buffer, capacity,
                              nil, 0, NI_NUMERICHOST) == 0,
                  isPublic(String(cString: buffer)) else { return .domainDenied }
            next = item.ai_next
        }
        return nil
    }
}

// HTTP 的区间是闭区间。即使声明的总长接近 Int64.max，也不能在相加时溢出。
struct InlineRange {
    static let limit = 256 * 1024
    let offset: Int64
    let last: Int64

    init(offset: Int64, count: Int) throws {
        guard offset >= 0, (1...Self.limit).contains(count),
              offset <= Int64.max - Int64(count) else { throw InlineMediaError.rangeUnsupported }
        self.offset = offset
        last = offset + Int64(count) - 1
    }

    func request(_ location: InlineLocation) -> URLRequest {
        var request = URLRequest(url: location.url, cachePolicy: .reloadIgnoringLocalCacheData,
                                 timeoutInterval: 12)
        request.httpShouldHandleCookies = false
        request.setValue("bytes=\(offset)-\(last)", forHTTPHeaderField: "Range")
        request.setValue("identity", forHTTPHeaderField: "Accept-Encoding")
        request.setValue("no-store", forHTTPHeaderField: "Cache-Control")
        return request
    }

    private static func decimal(_ value: Substring) -> Int64? {
        guard (1...19).contains(value.utf8.count), value.utf8.allSatisfy({ (48...57).contains($0) })
        else { return nil }
        return Int64(value)
    }

    func validate(_ response: HTTPURLResponse) throws -> InlineEntity {
        guard response.statusCode == 206 else {
            throw response.statusCode == 200 || response.statusCode == 416
                ? InlineMediaError.rangeUnsupported : InlineMediaError.network
        }
        let encoding = response.value(forHTTPHeaderField: "Content-Encoding")
        guard encoding == nil || encoding?.lowercased() == "identity",
              let type = response.value(forHTTPHeaderField: "Content-Type")?.lowercased(),
              !type.contains(","), let mime = type.split(separator: ";", omittingEmptySubsequences: false).first,
              ["video/mp4", "application/mp4", "application/octet-stream"].contains(
                  mime.trimmingCharacters(in: .whitespaces)) else { throw InlineMediaError.badSource }
        guard let range = response.value(forHTTPHeaderField: "Content-Range"),
              range.utf8.count <= 80, range.prefix(6).lowercased() == "bytes " else {
            throw InlineMediaError.rangeUnsupported
        }
        let fields = range.dropFirst(6).split(separator: "/", omittingEmptySubsequences: false)
        guard fields.count == 2, let total = Self.decimal(fields[1]), total > offset else {
            throw InlineMediaError.rangeUnsupported
        }
        let ends = fields[0].split(separator: "-", omittingEmptySubsequences: false)
        let upper = min(last, total - 1)
        guard ends.count == 2, Self.decimal(ends[0]) == offset, Self.decimal(ends[1]) == upper else {
            throw InlineMediaError.rangeUnsupported
        }
        let size = upper - offset + 1
        if let length = response.value(forHTTPHeaderField: "Content-Length"),
           Self.decimal(length[...]) != size { throw InlineMediaError.rangeUnsupported }
        guard response.expectedContentLength < 0 || response.expectedContentLength == size else {
            throw InlineMediaError.rangeUnsupported
        }
        let tag = response.value(forHTTPHeaderField: "ETag") ??
            response.value(forHTTPHeaderField: "Last-Modified")
        guard (tag?.utf8.count ?? 0) <= 512 else { throw InlineMediaError.badSource }
        return InlineEntity(total: total, size: Int(size), tag: tag)
    }
}

struct InlineEntity {
    let total: Int64
    let size: Int
    let tag: String?

    func matches(_ other: InlineEntity) -> Bool {
        total == other.total && tag == other.tag
    }
}

struct InlineBody {
    private let entity: InlineEntity
    private var data = Data()

    init(_ entity: InlineEntity) {
        self.entity = entity
        data.reserveCapacity(entity.size)
    }

    mutating func append(_ bytes: Data) throws {
        guard bytes.count <= entity.size - data.count else { throw InlineMediaError.rangeUnsupported }
        data.append(bytes)
    }

    func complete() throws -> InlineMediaBlock {
        guard data.count == entity.size else { throw InlineMediaError.rangeUnsupported }
        return InlineMediaBlock(data: data, totalLength: entity.total)
    }
}

// AVFoundation 与 URLSession 的回调共用串行队列。只有取消标记会跨队列立即改变。
final class InlineStop {
    private let lock = NSLock()
    private var stopped = false

    var isStopped: Bool {
        lock.lock()
        defer { lock.unlock() }
        return stopped
    }

    @discardableResult
    func stop() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if stopped { return false }
        stopped = true
        return true
    }
}

final class InlineTransport: NSObject, InlineInput, URLSessionDataDelegate, @unchecked Sendable {
    static let concurrency = 2
    private static let resolver: OperationQueue = {
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = concurrency
        queue.qualityOfService = .userInitiated
        return queue
    }()

    private final class Transfer {
        let range: InlineRange
        let reply: InlineMediaReply
        var location: InlineLocation
        var redirect: InlineLocation?
        var hops = 0
        var lookup: Operation?
        var task: URLSessionDataTask?
        var body: InlineBody?

        init(_ range: InlineRange, _ location: InlineLocation, _ reply: @escaping InlineMediaReply) {
            self.range = range
            self.location = location
            self.reply = reply
        }
    }

    let queue = DispatchQueue(label: "lx.inline.media", qos: .userInitiated)
    let lifetime = InlineStop()
    private let onQueue = DispatchSpecificKey<Bool>()
    private let origin: InlineLocation
    private let allowHost: (String) -> Bool
    private var session: URLSession?
    private var idle: DispatchWorkItem?
    private var active = [Transfer]()
    private var identity: InlineEntity?
    private var demand = false

    init(location: InlineLocation, allowHost: @escaping (String) -> Bool) {
        origin = location
        self.allowHost = allowHost
        super.init()
        queue.setSpecific(key: onQueue, value: true)
    }

    static func configuration() -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        config.urlCache = nil
        config.urlCredentialStorage = nil
        config.httpCookieStorage = nil
        config.httpCookieAcceptPolicy = .never
        config.httpShouldSetCookies = false
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        config.httpMaximumConnectionsPerHost = concurrency
        config.timeoutIntervalForRequest = 12
        config.timeoutIntervalForResource = 25
        config.waitsForConnectivity = false
        return config
    }

    private func connection() -> URLSession {
        if let session = session { return session }
        let delegates = OperationQueue()
        delegates.maxConcurrentOperationCount = 1
        delegates.underlyingQueue = queue
        let created = URLSession(configuration: Self.configuration(), delegate: self, delegateQueue: delegates)
        session = created
        return created
    }

    var authorized: Bool { !lifetime.isStopped && allowHost(origin.host) }

    // 没有 AV 读取需求时，提供方也不能继续读。短暂停顿可复用连接，长暂停主动关闭。
    func setDemand(_ value: Bool) {
        demand = value
        if !value { for transfer in active { finish(transfer, nil) } }
    }

    func shutdown() {
        lifetime.stop()
        setDemand(false)
        close()
        identity = nil
    }

    private func close() {
        idle?.cancel()
        idle = nil
        session?.invalidateAndCancel()
        session = nil
    }

    // 在登记时限制总数，提供方从其他线程连续提交也不能排出无限队列。
    func read(offset: Int64, count: Int, completion: @escaping InlineMediaReply) throws -> InlineMediaCancel {
        let range = try InlineRange(offset: offset, count: count)
        let transfer = Transfer(range, origin, completion)
        func begin() throws {
            guard demand, !lifetime.isStopped else { throw InlineMediaError.cancelled }
            guard active.count < Self.concurrency else { throw InlineMediaError.resourceLimit }
            guard authorized else { throw InlineMediaError.domainDenied }
            idle?.cancel()
            idle = nil
            active.append(transfer)
            resolve(transfer)
        }
        if DispatchQueue.getSpecific(key: onQueue) != nil {
            try begin()
        } else {
            try queue.sync(execute: begin)
        }
        return { [weak self, weak transfer] in
            guard let self = self, let transfer = transfer else { return }
            if DispatchQueue.getSpecific(key: self.onQueue) != nil {
                self.finish(transfer, nil)
            } else {
                self.queue.async { self.finish(transfer, nil) }
            }
        }
    }

    private func resolve(_ transfer: Transfer) {
        let host = transfer.location.host
        let lookup = BlockOperation { [weak self, weak transfer] in
            let failure = InlineAddress.resolve(host)
            self?.queue.async { [weak self, weak transfer] in
                guard let self = self, let transfer = transfer,
                      self.active.contains(where: { $0 === transfer }) else { return }
                transfer.lookup = nil
                if let failure = failure { self.finish(transfer, .failure(failure)); return }
                guard self.authorized, self.allowHost(host) else {
                    self.finish(transfer, .failure(.domainDenied))
                    return
                }
                let request = transfer.range.request(transfer.location)
                let task = self.connection().dataTask(with: request)
                transfer.task = task
                task.resume()
            }
        }
        transfer.lookup = lookup
        Self.resolver.addOperation(lookup)
    }

    private func find(_ task: URLSessionTask) -> Transfer? {
        active.first { $0.task === task }
    }

    private func finish(_ transfer: Transfer, _ result: Result<InlineMediaBlock, InlineMediaError>?) {
        guard let index = active.firstIndex(where: { $0 === transfer }) else { return }
        active.remove(at: index)
        transfer.lookup?.cancel()
        transfer.task?.cancel()
        transfer.body = nil
        if active.isEmpty && session != nil {
            let work = DispatchWorkItem { [weak self] in
                guard let self = self, self.active.isEmpty else { return }
                self.close()
            }
            idle = work
            queue.asyncAfter(deadline: .now() + 4, execute: work)
        }
        if let result = result, !lifetime.isStopped { transfer.reply(result) }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                    completionHandler: @escaping (URLRequest?) -> Void) {
        // 不复用重定向请求的任何头，也不给系统机会自动跟随。
        guard let transfer = find(task) else { completionHandler(nil); return }
        do {
            guard authorized else { throw InlineMediaError.domainDenied }
            guard transfer.redirect == nil, transfer.body == nil else { throw InlineMediaError.badSource }
            transfer.redirect = try transfer.location.redirect(response, to: request.url, hops: transfer.hops,
                                                               allowHost: allowHost)
            // 等这一跳的连接统计及完成回调，才能开始下一跳。不要下载重定向正文。
            completionHandler(nil)
            task.cancel()
        } catch {
            completionHandler(nil)
            finish(transfer, .failure(error as? InlineMediaError ?? .badSource))
        }
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask,
                    didReceive response: URLResponse,
                    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
        guard let transfer = find(dataTask), transfer.redirect == nil else { completionHandler(.cancel); return }
        do {
            guard authorized else { throw InlineMediaError.domainDenied }
            guard let http = response as? HTTPURLResponse, transfer.body == nil else {
                throw InlineMediaError.badSource
            }
            try transfer.location.check(http.url, allowHost: allowHost)
            let entity = try transfer.range.validate(http)
            if let identity = identity, !identity.matches(entity) { throw InlineMediaError.badSource }
            identity = entity
            transfer.body = InlineBody(entity)
            completionHandler(.allow)
        } catch {
            completionHandler(.cancel)
            finish(transfer, .failure(error as? InlineMediaError ?? .network))
        }
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard let transfer = find(dataTask), transfer.redirect == nil else { return }
        guard authorized, allowHost(transfer.location.host) else {
            finish(transfer, .failure(.domainDenied))
            return
        }
        do {
            guard transfer.body != nil else { throw InlineMediaError.rangeUnsupported }
            try transfer.body?.append(data)
        } catch {
            finish(transfer, .failure(.rangeUnsupported))
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didFinishCollecting metrics: URLSessionTaskMetrics) {
        guard let transfer = find(task) else { return }
        for transaction in metrics.transactionMetrics {
            if let peer = transaction.remoteAddress, !InlineAddress.isPublic(peer) {
                finish(transfer, .failure(.domainDenied))
                return
            }
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let transfer = find(task) else { return }
        do {
            guard authorized else { throw InlineMediaError.domainDenied }
            if let next = transfer.redirect {
                guard error == nil || (error as? URLError)?.code == .cancelled else {
                    throw InlineMediaError.network
                }
                guard allowHost(transfer.location.host), allowHost(next.host) else {
                    throw InlineMediaError.domainDenied
                }
                transfer.redirect = nil
                transfer.task = nil
                transfer.location = next
                transfer.hops += 1
                resolve(transfer)
                return
            }
            guard error == nil else { throw InlineMediaError.network }
            try transfer.location.check(task.response?.url, allowHost: allowHost)
            guard let body = transfer.body else { throw InlineMediaError.rangeUnsupported }
            finish(transfer, .success(try body.complete()))
        } catch {
            finish(transfer, .failure(error as? InlineMediaError ?? .network))
        }
    }

    func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge,
                    completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
        let space = challenge.protectionSpace
        let host = space.host.lowercased()
        guard space.authenticationMethod == NSURLAuthenticationMethodServerTrust, authorized,
              active.contains(where: { $0.location.host == host && $0.task != nil }), allowHost(host) else {
            completionHandler(.cancelAuthenticationChallenge, nil)
            return
        }
        completionHandler(.performDefaultHandling, nil)
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didReceive challenge: URLAuthenticationChallenge,
                    completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
        urlSession(session, didReceive: challenge, completionHandler: completionHandler)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask,
                    willCacheResponse proposedResponse: CachedURLResponse,
                    completionHandler: @escaping (CachedURLResponse?) -> Void) {
        completionHandler(nil)
    }
}
