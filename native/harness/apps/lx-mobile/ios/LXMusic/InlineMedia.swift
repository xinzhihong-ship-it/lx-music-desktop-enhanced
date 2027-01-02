import AVFoundation
import Foundation

// 只给正式集成的原生提供方。每次读取都针对同一个媒体，返回数据及对应的总长度。
// 读取范围内必须完整返回，只有遇到文件末尾才能缩短。禁止预取、落盘和保留已交付的数据。
struct InlineMediaBlock {
    let data: Data
    let totalLength: Int64
}

typealias InlineMediaReply = (Result<InlineMediaBlock, InlineMediaError>) -> Void
typealias InlineMediaCancel = () -> Void

protocol InlineMediaReader: AnyObject {
    // 不阻塞调用方。返回的取消函数必须幂等，能中止本次读取及其依赖的读取。
    // 完成回调至多一次，允许任意线程，取消后可以不回调。
    func read(offset: Int64, count: Int, completion: @escaping InlineMediaReply) throws -> InlineMediaCancel
}

extension InlineMediaReader {
    var maximumReadLength: Int { InlineRange.limit }
}

// The asset loader owns the lifetime of its input. The provider sees only InlineMediaReader.
protocol InlineInput: InlineMediaReader {
    var queue: DispatchQueue { get }
    var lifetime: InlineStop { get }
    var authorized: Bool { get }
    func setDemand(_ value: Bool)
    func shutdown()
}

// 初始化只接收不透明凭据和受限的原始字节读取器，不做 I/O。提供方负责授权及转换。
// read 使用自包含 MP4 的偏移和总长，可同时收到两次读取。cancel 终止整个实例并释放凭据。
protocol InlineMediaProvider: InlineMediaReader {
    init(key: Data, reader: InlineMediaReader) throws
    func cancel()
}

private final class InlineRestrictedReader: InlineMediaReader {
    private weak var transport: InlineInput?

    init(_ transport: InlineInput) { self.transport = transport }

    func read(offset: Int64, count: Int, completion: @escaping InlineMediaReply) throws -> InlineMediaCancel {
        guard let transport = transport else { throw InlineMediaError.cancelled }
        return try transport.read(offset: offset, count: count, completion: completion)
    }
}

final class InlineMedia {
    private static let lock = NSLock()
    private static var registered: InlineMediaProvider.Type?

    private static var provider: InlineMediaProvider.Type? {
        lock.lock()
        defer { lock.unlock() }
        return registered
    }

    static var protectedAvailable: Bool { provider != nil }

    // 唯一接入点，应用启动时由原生代码调用一次。未集成时不注册。
    @discardableResult
    static func registerProvider(_ type: InlineMediaProvider.Type) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        guard registered == nil else { return false }
        registered = type
        return true
    }

    let asset: AVURLAsset
    private let cancelLock = NSLock()
    private var loader: InlineLoader?

    init(input transport: InlineInput, key: Data?, failure: @escaping (String) -> Void) throws {
        let provider: InlineMediaProvider?
        if let key {
            guard !key.isEmpty && key.count <= 65536 else { throw InlineMediaError.badSource }
            guard let type = Self.provider else { throw InlineMediaError.decoderUnavailable }
            do {
                provider = try type.init(key: key, reader: InlineRestrictedReader(transport))
            } catch {
                throw error as? InlineMediaError ?? InlineMediaError.decode
            }
        } else {
            provider = nil
        }
        // AVFoundation 只看到本次播放的标识。文件内的 dref、引用影片等一律不能另取数据。
        guard let local = URL(string: "lx-inline://asset/\(UUID().uuidString).mp4") else {
            throw InlineMediaError.badSource
        }
        var options: [String: Any] = [
            AVURLAssetReferenceRestrictionsKey: NSNumber(value: AVAssetReferenceRestrictions.forbidAll.rawValue)
        ]
        if #available(iOS 17.0, macOS 14.0, *) {
            options[AVURLAssetOverrideMIMETypeKey] = "video/mp4"
        }
        asset = AVURLAsset(url: local, options: options)
        let delegate = InlineLoader(url: local, transport: transport, provider: provider, failure: failure)
        loader = delegate
        asset.resourceLoader.setDelegate(delegate, queue: transport.queue)
    }

    // AVFoundation can request the entire rest of the file even with a small
    // preferredForwardBufferDuration. Keep the request open and pace its responses.
    func holdReads(_ value: Bool) {
        cancelLock.lock()
        let delegate = loader
        cancelLock.unlock()
        delegate?.holdReads(value)
    }

    func setDuration(_ seconds: Double) {
        cancelLock.lock()
        let delegate = loader
        cancelLock.unlock()
        delegate?.setDuration(seconds)
    }

    func cancel() {
        cancelLock.lock()
        let delegate = loader
        loader = nil
        cancelLock.unlock()
        guard let delegate = delegate else { return }
        delegate.stop(asset)
    }

    deinit { cancel() }
}

// 元信息请求也要先验文件头。只固定这 16 字节，以后从 0 拖回时不会交给播放器另一种格式。
struct InlineMP4 {
    static let prefixLength = 16
    let prefix: Data
    let total: Int64

    init(_ block: InlineMediaBlock) throws {
        let bytes = block.data
        let size = bytes.prefix(4).reduce(Int64(0)) { ($0 << 8) | Int64($1) }
        let brand = String(decoding: bytes.dropFirst(8).prefix(4), as: UTF8.self)
        let brands = ["isom", "iso2", "iso3", "iso4", "iso5", "iso6", "iso7", "iso8", "iso9",
                      "mp41", "mp42", "avc1", "hvc1", "hev1", "M4V ", "M4VH", "M4VP"]
        guard bytes.count == Self.prefixLength, (16...4096).contains(size), size % 4 == 0,
              block.totalLength >= size + 8, bytes.dropFirst(4).starts(with: "ftyp".utf8),
              brands.contains(brand) else { throw InlineMediaError.badSource }
        prefix = Data(Array(bytes))
        total = block.totalLength
    }
}

// 请求到文件尾时忽略 requestedLength。先裁到文件长再相加，支持远大于内存的请求。
struct InlineWindow {
    var position: Int64
    let end: Int64
    var count: Int { Int(min(end - position, Int64(InlineRange.limit))) }

    init(start: Int64, current: Int64, length: Int, toEnd: Bool, total: Int64) throws {
        guard start >= 0, current >= 0, total > 0, toEnd || length >= 0 else {
            throw InlineMediaError.rangeUnsupported
        }
        let offset = min(start, total)
        end = toEnd ? total : offset + min(Int64(length), total - offset)
        position = min(max(offset, current), end)
    }
}

// Only count the playable interval at the playhead. Do not throttle an index lookup
// or a seek based on data at the previous position. Hysteresis avoids churn per frame.
struct InlineReadAhead {
    private(set) var held = false
    private var resting = false
    mutating func update(seconds: Double, paused: Bool, seeking: Bool,
                         suspended: Bool = false, waiting: Bool = false) -> Bool {
        let previous = held
        if suspended { held = true }
        else if seeking || !seconds.isFinite { held = false }
        else if paused { held = seconds >= 1 }
        // On resume the playhead may be stationary. It cannot consume enough
        // data to cross the low watermark until the player has actually started.
        else if resting || waiting { held = seconds >= 6 }
        else { held = held ? seconds > 3 : seconds >= 6 }
        resting = suspended || paused
        return previous != held
    }
}

// loadedTimeRanges can lag behind completed reads by a second or more. Bound the
// bytes issued on the loader queue as well. Each quarter second allows roughly
// 0.75 seconds of the average bitrate, enough to refill while playing at 2x.
// Unused credit expires. There is no clock running while idle.
struct InlineReadBudget {
    static let interval: UInt64 = 250_000_000
    private(set) var next: UInt64 = 0
    private var left = 0
    var duration = 0.0

    mutating func take(_ count: Int, total: Int64, now: UInt64) -> Int {
        if now >= next {
            next = now + Self.interval
            let block = InlineRange.limit
            if duration.isFinite && duration > 0 {
                let bytes = Double(total) / duration * 0.75
                let quantum = 16 * 1024
                let capped = Int(min(Double(8 * block), max(Double(quantum), bytes)))
                left = (capped + quantum - 1) / quantum * quantum
            } else {
                left = block
            }
        }
        let issued = min(count, left)
        left -= issued
        return issued
    }
}

private final class InlineLoader: NSObject, AVAssetResourceLoaderDelegate {
    private final class Flight {
        let delivered = InlineStop()
        var cancel: InlineMediaCancel?
        var timeout: DispatchSourceTimer?

        func release(abort: Bool) {
            delivered.stop()
            timeout?.cancel()
            timeout = nil
            let action = cancel
            cancel = nil
            if abort { action?() }
        }
    }

    private final class Pending {
        let request: AVAssetResourceLoadingRequest
        var window: InlineWindow?
        var flight: Flight?
        private var completed = false
        var done: Bool { completed || request.isCancelled || request.isFinished }

        init(_ request: AVAssetResourceLoadingRequest) { self.request = request }

        func finish(_ error: InlineMediaError? = nil) {
            guard !done else { return }
            completed = true
            if let error { request.finishLoading(with: error) }
            else { request.finishLoading() }
        }
    }

    private let url: URL
    private let transport: InlineInput
    private var provider: InlineMediaProvider?
    private var failure: ((String) -> Void)?
    private let dismissed = InlineStop()
    private var movie: InlineMP4?
    private var probing: Flight?
    private var pending = [Pending]()
    private var ended = false
    private var held = false
    private var budget = InlineReadBudget()
    private var refill: DispatchWorkItem?

    init(url: URL, transport: InlineInput, provider: InlineMediaProvider?,
         failure: @escaping (String) -> Void) {
        self.url = url
        self.transport = transport
        self.provider = provider
        self.failure = failure
        super.init()
    }

    func stop(_ asset: AVURLAsset) {
        dismissed.stop()
        transport.lifetime.stop()
        // Revoke access immediately. Finish accepted requests on their delegate
        // queue before AVFoundation cancels property loads and releases the asset.
        // Racing those two operations can finish the same request twice.
        transport.queue.async {
            self.end(.cancelled)
            asset.resourceLoader.setDelegate(nil, queue: nil)
            asset.cancelLoading()
        }
    }

    func holdReads(_ value: Bool) {
        transport.queue.async { [weak self] in
            guard let self, !self.ended, self.held != value else { return }
            self.held = value
            if value { self.cancelRefill() }
            self.pump()
        }
    }

    func setDuration(_ seconds: Double) {
        transport.queue.async { [weak self] in self?.budget.duration = seconds }
    }

    private func cancelRefill() {
        refill?.cancel()
        refill = nil
    }

    private func waitForCredit() {
        guard refill == nil else { return }
        let task = DispatchWorkItem { [weak self] in
            self?.refill = nil
            self?.pump()
        }
        refill = task
        transport.queue.asyncAfter(deadline: DispatchTime(uptimeNanoseconds: budget.next), execute: task)
    }

    private func end(_ error: InlineMediaError) {
        guard !ended else { return }
        ended = true
        cancelRefill()
        transport.lifetime.stop()
        if let report = failure, error != .cancelled {
            DispatchQueue.main.async { [dismissed] in
                if !dismissed.isStopped { report(error.rawValue) }
            }
        }
        failure = nil
        probing?.release(abort: true)
        probing = nil
        for item in pending {
            item.flight?.release(abort: true)
            item.finish(error)
        }
        pending.removeAll()
        movie = nil
        provider?.cancel()
        provider = nil
        transport.shutdown()
    }

    func resourceLoader(_ resourceLoader: AVAssetResourceLoader,
                        shouldWaitForLoadingOfRequestedResource request: AVAssetResourceLoadingRequest) -> Bool {
        guard !ended, !dismissed.isStopped, !request.isCancelled, !request.isFinished else { return false }
        guard request.request.url?.absoluteString == url.absoluteString,
              request.contentInformationRequest != nil || request.dataRequest != nil else {
            request.finishLoading(with: InlineMediaError.badSource)
            end(.badSource)
            return true
        }
        discardCancelled()
        guard pending.count < 8 else {
            request.finishLoading(with: InlineMediaError.resourceLimit)
            end(.resourceLimit)
            return true
        }
        pending.append(Pending(request))
        pump()
        return true
    }

    func resourceLoader(_ resourceLoader: AVAssetResourceLoader, didCancel request: AVAssetResourceLoadingRequest) {
        discardCancelled(request)
        pump()
    }

    private func discardCancelled(_ request: AVAssetResourceLoadingRequest? = nil) {
        pending.removeAll { item in
            guard item.done || item.request === request else { return false }
            item.flight?.release(abort: true)
            return true
        }
    }

    private func pump() {
        guard !ended, !dismissed.isStopped else { return }
        discardCancelled()
        // Let at most the already issued blocks finish. Do not cancel the AV request
        // or start timeouts while waiting for the playhead to consume its buffer.
        transport.setDemand(!pending.isEmpty && (!held || probing != nil || pending.contains { $0.flight != nil }))
        guard !pending.isEmpty else {
            cancelRefill()
            probing?.release(abort: true)
            probing = nil
            return
        }
        do {
            guard transport.authorized else { throw InlineMediaError.domainDenied }
            guard let movie = movie else {
                if probing == nil && !held {
                    probing = try read(nil, offset: 0, count: InlineMP4.prefixLength)
                }
                return
            }
            var slots = held ? 0 : InlineTransport.concurrency - pending.filter { $0.flight != nil }.count
            for item in pending where item.flight == nil && !item.done {
                let request = item.request
                if item.window == nil, let info = request.contentInformationRequest {
                    let type = AVFileType.mp4.rawValue
                    guard info.allowedContentTypes?.contains(type) != false else {
                        throw InlineMediaError.badSource
                    }
                    info.contentType = type
                    info.contentLength = movie.total
                    info.isByteRangeAccessSupported = true
                }
                guard let data = request.dataRequest else { item.finish(); continue }
                if item.window == nil {
                    item.window = try InlineWindow(start: data.requestedOffset, current: data.currentOffset,
                                                   length: data.requestedLength,
                                                   toEnd: data.requestsAllDataToEndOfResource, total: movie.total)
                }
                guard var window = item.window else { throw InlineMediaError.badSource }
                if window.position < Int64(movie.prefix.count), window.count > 0 {
                    let from = Int(window.position)
                    let until = min(movie.prefix.count, from + window.count)
                    data.respond(with: movie.prefix.subdata(in: from..<until))
                    window.position = Int64(until)
                    item.window = window
                }
                if window.count == 0 {
                    item.finish()
                } else if slots > 0 && !item.done {
                    let count = budget.take(window.count, total: movie.total, now: DispatchTime.now().uptimeNanoseconds)
                    guard count > 0 else { waitForCredit(); continue }
                    slots -= 1
                    item.flight = try read(item, offset: window.position, count: count)
                }
            }
            discardCancelled()
            if pending.isEmpty { cancelRefill(); transport.setDemand(false) }
        } catch {
            end(error as? InlineMediaError ?? .decode)
        }
    }

    private func read(_ item: Pending?, offset: Int64, count: Int) throws -> Flight {
        let flight = Flight()
        let reader: InlineMediaReader
        if let provider = provider { reader = provider } else { reader = transport }
        let queue = transport.queue
        let total = movie?.total
        let converting = provider != nil
        flight.cancel = try reader.read(offset: offset, count: count) { [weak self, weak item, weak flight] result in
            guard let flight = flight, flight.delivered.stop() else { return }
            // 在入队之前拒绝提供方的超量数据和重复回调，切断大缓冲区的 Data 切片引用。
            let checked = result.flatMap { block -> Result<InlineMediaBlock, InlineMediaError> in
                guard block.data.count == count, block.totalLength >= offset + Int64(count),
                      total == nil || total == block.totalLength else {
                    return .failure(converting ? .decode : .badSource)
                }
                if converting {
                    let copy = block.data.subdata(in: block.data.startIndex..<block.data.endIndex)
                    return .success(InlineMediaBlock(data: copy, totalLength: block.totalLength))
                }
                return .success(block)
            }
            queue.async { [weak self, weak item, weak flight] in
                guard let self = self, let flight = flight, flight.cancel != nil,
                      !self.ended, !self.dismissed.isStopped else { return }
                flight.release(abort: false)
                // 先保住本次接收者，避免移除已取消的项后把迟到的回调认成探测请求。
                let recipient = item
                self.discardCancelled()
                if self.pending.isEmpty || recipient?.done == true { self.pump(); return }
                do {
                    guard self.transport.authorized else { throw InlineMediaError.domainDenied }
                    let block = try checked.get()
                    if let item = recipient {
                        guard item.flight === flight, let data = item.request.dataRequest, !item.done else {
                            self.pump()
                            return
                        }
                        item.flight = nil
                        data.respond(with: block.data)
                        item.window?.position += Int64(count)
                        // 长请求每次只取一段，让拖动、尾部索引等其他请求也有机会读取。
                        self.pending.removeAll { $0 === item }
                        self.pending.append(item)
                    } else {
                        guard self.probing === flight else { return }
                        self.probing = nil
                        self.movie = try InlineMP4(block)
                    }
                    self.pump()
                } catch {
                    self.end(error as? InlineMediaError ?? .decode)
                }
            }
        }
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now() + 35)
        timer.setEventHandler { [weak self, weak flight] in
            guard flight?.cancel != nil else { return }
            self?.end(converting ? .decode : .network)
        }
        flight.timeout = timer
        timer.resume()
        return flight
    }
}
