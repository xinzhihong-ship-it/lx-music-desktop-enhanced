// 在 native/harness 下单独编译，不加入应用 target。默认离线，--caminandes 另测真实视频。
// xcrun swiftc -swift-version 5 -parse-as-library -target "$(uname -m)-apple-macosx13.0" \
//   apps/lx-mobile/ios/LXMusic/{InlineRanges,InlineMedia,InlineSource}.swift tests/{InlineFixture,InlineMediaTests}.swift -o InlineMediaTests
import Foundation
import AVFoundation

@main
struct InlineMediaTests {
    static let video = "https://Media.Example.com:443/film.mp4?q=a%2Fb"
    static let origin = URL(string: video)!

    static func check(_ pass: Bool, line: Int = #line) {
        if !pass { fatalError("InlineMediaTests line \(line)") }
    }

    static func rejects<T>(_ expected: InlineMediaError? = nil, line: Int = #line,
                           _ run: () throws -> T) {
        do {
            _ = try run()
            fatalError("unexpected acceptance line \(line)")
        } catch let code as InlineMediaError {
            check(expected == nil || expected == code, line: line)
        } catch {
            fatalError("unexpected error line \(line)")
        }
    }

    static func response(_ status: Int, _ headers: [String: String], url: URL = origin) -> HTTPURLResponse {
        HTTPURLResponse(url: url, statusCode: status, httpVersion: "HTTP/1.1", headerFields: headers)!
    }

    static func locations() throws {
        var hosts: [String] = []
        let location = try InlineLocation(video) { hosts.append($0); return $0 == "media.example.com" }
        check(hosts == ["media.example.com"] && location.url.absoluteString == video)
        rejects(.domainDenied) { try InlineLocation(video) { _ in false } }
        rejects(.domainDenied) { try location.check(origin, allowHost: { _ in false }) }
        rejects(.domainDenied) {
            try location.check(URL(string: "https://media.example.com/other"), allowHost: { _ in true })
        }
        for name in [
            "", "localhost", "localhost.localdomain", "a.localhost", "lan.home", "a.home.arpa",
            "foo.local", "printer.lan", "machine.internal", "localhost.", "127.0.0.1", "127.1",
            "0177.0.0.1", "0x7f.0x0.0x0.0x1", "0x7f000001", "2130706433", "[::1]",
            "[::ffff:127.0.0.1]", "host.com:80", "host.com:", "host.com:0443", "host.com:443:443",
            "u:p@host.com", "u@host.com", "@host.com", "host.com@evil.com", "host.com%40evil.com",
            "host%2ecom", "host.com.", ".test.com", "*.example.com", "a..com", "a.-cdn.com",
            "host-.com", "a_b.net", "a.xn--test.org", "例子.com", "a。com", "a.c", "a.999",
            "a" + String(repeating: "b", count: 63) + ".com"
        ] {
            rejects { try InlineLocation("https://\(name)/v") { _ in true } }
        }
        for raw in ["http://a.com/v", "file:///v", " https://a.com/v", "https://a.com/v#x",
                    "https://a.com\\@evil.com/v", "https://a.com/%z1", "https://a.com/%f",
                    "https://a.com/v\r\n", "https://a.com/v.m3u8?q=1", "https://a.com/v.MPD",
                    "https://a.com/" + String(repeating: "a", count: 8192)] {
            rejects { try InlineLocation(raw) { _ in true } }
        }
        for local in ["0.1.2.3", "10.0.0.1", "127.0.0.1", "169.254.169.254", "100.64.0.1",
                      "172.16.1.1", "192.168.0.1", "198.18.0.1", "224.0.0.1", "255.255.255.255",
                      "::", "::1", "::ffff:10.1.2.3", "fc00::1", "fe80::1", "ff00::2", "2001:db8::1",
                      "64:ff9b::7f00:1", "2002:7f00:1::", "garbage"] {
            check(!InlineAddress.isPublic(local))
        }
        for remote in ["1.1.1.1", "2606:4700:4700::1111", "64:ff9b::101:101"] {
            check(InlineAddress.isPublic(remote))
        }

        let target = URL(string: "https://cdn.example.com/movie")!
        let redirect = response(307, ["Location": target.absoluteString])
        let granted = { (host: String) in ["media.example.com", "cdn.example.com"].contains(host) }
        let next = try location.redirect(redirect, to: target, hops: 2, allowHost: granted)
        check(next.host == "cdn.example.com")
        rejects { try location.redirect(redirect, to: target, hops: 3, allowHost: granted) }
        rejects(.domainDenied) {
            try location.redirect(redirect, to: target, hops: 0, allowHost: { $0 == location.host })
        }
        rejects(.domainDenied) {
            try location.redirect(redirect, to: target, hops: 0, allowHost: { $0 == next.host })
        }
        rejects {
            try location.redirect(response(302, ["Location": "https://%63dn.example.com/movie"]),
                                  to: target, hops: 0, allowHost: granted)
        }
        let relative = response(302, ["Location": "/sibling.mp4"])
        let sibling = URL(string: "/sibling.mp4", relativeTo: origin)!.absoluteURL
        check(try location.redirect(relative, to: sibling, hops: 0, allowHost: granted).url == sibling)
        rejects { try location.redirect(relative, to: target, hops: 0, allowHost: granted) }
    }

    static func ranges() throws {
        let range = try InlineRange(offset: 12, count: 8)
        let location = try InlineLocation(video) { _ in true }
        let request = range.request(location)
        check(request.value(forHTTPHeaderField: "Range") == "bytes=12-19")
        check(request.value(forHTTPHeaderField: "Accept-Encoding") == "identity")
        check(!request.httpShouldHandleCookies && request.httpBody == nil)
        for field in ["Cookie", "Authorization", "Proxy-Authorization", "Referer"] {
            check(request.value(forHTTPHeaderField: field) == nil)
        }
        let config = InlineTransport.configuration()
        check(config.urlCache == nil && config.urlCredentialStorage == nil && config.httpCookieStorage == nil)
        check(!config.httpShouldSetCookies && config.httpCookieAcceptPolicy == .never)
        check(config.requestCachePolicy == .reloadIgnoringLocalCacheData)
        check(InlineRange.limit * InlineTransport.concurrency <= 512 * 1024)
        for (position, length) in [(Int64(-1), 1), (0, 0), (0, -1), (0, InlineRange.limit + 1),
                                   (Int64.max, 1), (Int64.max - 1, 2)] {
            rejects(.rangeUnsupported) { try InlineRange(offset: position, count: length) }
        }
        let headers = ["Content-Type": "video/mp4", "Content-Range": "bytes 12-19/100",
                       "Content-Length": "8", "ETag": "\"revision\""]
        let entity = try range.validate(response(206, headers))
        check(entity.size == 8 && entity.total == 100)
        check(!entity.matches(InlineEntity(total: 99, size: 8, tag: entity.tag)))
        check(!entity.matches(InlineEntity(total: 100, size: 8, tag: nil)))
        var body = InlineBody(entity)
        try body.append(Data([1, 2, 3]))
        rejects(.rangeUnsupported) { try body.complete() }
        rejects(.rangeUnsupported) { try body.append(Data(count: 6)) }
        try body.append(Data([4, 5, 6, 7, 8]))
        let block = try body.complete()
        check(block.data == Data([1, 2, 3, 4, 5, 6, 7, 8]) && block.totalLength == 100)
        rejects(.rangeUnsupported) { try body.append(Data([9])) }
        let tail = try range.validate(response(206, ["Content-Range": "bytes 12-14/15",
                                                    "Content-Type": "application/octet-stream"]))
        check(tail.total == 15 && tail.size == 3)
        for status in [200, 204, 301, 401, 416, 500] {
            rejects { try range.validate(response(status, headers)) }
        }
        for invalid in ["", "items 12-19/100", "bytes 12-19/*", "bytes 12-19/19", "bytes 12-19/0",
                        "bytes 10-19/100", "bytes 12-18/100", "bytes 12-20/100", "bytes +12-19/100",
                        "bytes 12-19/+100", "bytes 12-19/100, 0-1/100", "bytes 12-19/9223372036854775808",
                        "bytes 12-19/100/200", "bytes 12--19/100", "bytes 12-19/-1"] {
            var changed = headers
            changed["Content-Range"] = invalid
            rejects { try range.validate(response(206, changed)) }
        }
        for (field, value) in [("Content-Length", "7"), ("Content-Length", "+8"),
                               ("Content-Encoding", "gzip"), ("Content-Type", "multipart/byteranges"),
                               ("Content-Type", "application/vnd.apple.mpegurl"), ("Content-Type", "text/html")] {
            var changed = headers
            changed[field] = value
            rejects { try range.validate(response(206, changed)) }
        }
    }

    static func windowsAndHeaders() throws {
        var budget = InlineReadBudget()
        let tick = InlineReadBudget.interval, block = InlineRange.limit
        check(budget.take(block, total: 1_000_000, now: 0) == block)
        check(budget.take(block, total: 1_000_000, now: tick - 1) == 0)
        budget.duration = 60
        check(budget.take(block, total: 1_000_000, now: tick) == 16 * 1024)
        check(budget.take(block, total: 1_000_000, now: tick * 90) == 16 * 1024)
        check(budget.take(block, total: 1_000_000, now: tick * 90) == 0)
        budget.duration = .leastNonzeroMagnitude
        for _ in 0..<8 { check(budget.take(block, total: Int64.max, now: tick * 91) == block) }
        check(budget.take(1, total: Int64.max, now: tick * 91) == 0)
        var ahead = InlineReadAhead()
        check(!ahead.update(seconds: 5, paused: false, seeking: false))
        check(ahead.update(seconds: 6, paused: false, seeking: false) && ahead.held)
        check(!ahead.update(seconds: 4, paused: false, seeking: false) && ahead.held)
        check(ahead.update(seconds: 3, paused: false, seeking: false) && !ahead.held)
        check(ahead.update(seconds: 2, paused: true, seeking: false) && ahead.held)
        check(ahead.update(seconds: 3.2, paused: false, seeking: false) && !ahead.held)
        check(ahead.update(seconds: 7.3, paused: true, seeking: false) && ahead.held)
        check(!ahead.update(seconds: 7.3, paused: false, seeking: false, waiting: true) && ahead.held)
        check(ahead.update(seconds: 4, paused: false, seeking: false, waiting: true) && !ahead.held)
        check(ahead.update(seconds: 2, paused: true, seeking: false) && ahead.held)
        check(ahead.update(seconds: 20, paused: true, seeking: true) && !ahead.held)
        check(!ahead.update(seconds: 0, paused: true, seeking: false))
        check(ahead.update(seconds: 0, paused: true, seeking: true, suspended: true) && ahead.held)
        check(ahead.update(seconds: 0, paused: true, seeking: true) && !ahead.held)
        let whole = try InlineWindow(start: 20, current: 0, length: 0, toEnd: true, total: Int64.max)
        check(whole.position == 20 && whole.count == InlineRange.limit && whole.end == Int64.max)
        let resumed = try InlineWindow(start: 20, current: 23, length: 9, toEnd: false, total: 100)
        check(resumed.position == 23 && resumed.count == 6 && resumed.end == 29)
        let last = try InlineWindow(start: Int64.max - 2, current: 0, length: Int.max,
                                    toEnd: false, total: Int64.max)
        check(last.count == 2 && last.end == Int64.max)
        check(try InlineWindow(start: 77, current: 77, length: 80, toEnd: false, total: 77).count == 0)
        rejects { try InlineWindow(start: -1, current: 0, length: 20, toEnd: false, total: 77) }
        rejects { try InlineWindow(start: 0, current: 0, length: -1, toEnd: false, total: 77) }

        let header = Data([0, 0, 0, 24]) + Data("ftypisom".utf8) + Data(count: 4)
        let info = try InlineMP4(InlineMediaBlock(data: header, totalLength: 100))
        check(info.total == 100 && info.prefix == header)
        var avif = header, odd = header, missing = header
        avif.replaceSubrange(8..<12, with: "avif".utf8)
        odd[3] = 25
        missing.replaceSubrange(4..<8, with: "moov".utf8)
        let invalids: [Data] = [Data("#EXTM3U\n#EXT-X-M".utf8), Data(count: 16),
                                Data(header.dropFirst()), avif, odd, missing]
        for invalid in invalids {
            rejects(.badSource) { try InlineMP4(InlineMediaBlock(data: invalid, totalLength: 100)) }
        }
        rejects(.badSource) { try InlineMP4(InlineMediaBlock(data: header, totalLength: 24)) }
    }

    @MainActor
    static func assetPolicy() async throws {
        check(!InlineMedia.protectedAvailable)
        rejects(.decoderUnavailable) {
            try InlineMedia(url: video, key: Data([1]), allowHost: { _ in true }, failure: { _ in })
        }
        rejects(.domainDenied) {
            try InlineMedia(url: video, key: nil, allowHost: { _ in false }, failure: { _ in })
        }
        let denied = InlineStop()
        var errors = [String]()
        rejects(.badSource) {
            try InlineMedia(url: video, key: Data(), allowHost: { _ in true }, failure: { _ in })
        }
        let media = try InlineMedia(url: video, key: nil, allowHost: { _ in !denied.isStopped }) { code in
            dispatchPrecondition(condition: .onQueue(.main))
            errors.append(code)
        }
        check(media.asset.referenceRestrictions == .forbidAll)
        check(media.asset.url.scheme == "lx-inline" && media.asset.url.pathExtension == "mp4")
        check(media.asset.url.query == nil && media.asset.url.host != origin.host)
        let other = try InlineMedia(url: video, key: nil, allowHost: { _ in true }) { _ in
            fatalError("cancelled asset emitted an error")
        }
        check(other.asset.url != media.asset.url)
        other.cancel()
        other.cancel()
        // 初始化时通过，AVFoundation 首次索取媒体前撤销。不能发起 DNS 或网络访问。
        denied.stop()
        let pending = Task { _ = try? await media.asset.load(.isPlayable) }
        for _ in 0..<200 {
            if !errors.isEmpty { break }
            try await Task.sleep(nanoseconds: 25_000_000)
        }
        pending.cancel()
        media.cancel()
        try await Task.sleep(nanoseconds: 50_000_000)
        check(errors == [InlineMediaError.domainDenied.rawValue])
    }

    // 与 tests/film/film-test.js 第 1 集相同。Caminandes, Blender Foundation, CC BY 3.0。
    // 只让 AVFoundation 按时间读取实际视频帧，不输出网络错误详情、媒体或地址。
    @MainActor
    static func caminandes(file: String? = nil) async throws {
        let url = "https://archive.org/download/Caminandes1LlamaDrama/01_llama_drama_1080p.mp4"
        let fail: (String) -> Void = { code in
            dispatchPrecondition(condition: .onQueue(.main))
            fatalError("media failed: \(code)")
        }
        let media: InlineMedia
        var fixture: InlineFixture?
        if let file {
            let input = try InlineFixture(URL(fileURLWithPath: file), allowed: { true })
            fixture = input
            media = try InlineMedia(input: input, key: nil, failure: fail)
        } else {
            media = try InlineMedia(url: url, key: nil, allowHost: {
                $0 == "archive.org" || $0.hasSuffix(".archive.org")
            }, failure: fail)
        }
        defer { media.cancel() }
        check(try await media.asset.load(.isPlayable))
        let seconds = try await media.asset.load(.duration).seconds
        check(seconds.isFinite && seconds > 4)
        let audio = try await media.asset.loadTracks(withMediaType: .audio)
        let video = try await media.asset.loadTracks(withMediaType: .video)
        check(!audio.isEmpty && !video.isEmpty)
        let reader = try AVAssetReader(asset: media.asset)
        let output = AVAssetReaderTrackOutput(track: audio[0], outputSettings: [AVFormatIDKey: kAudioFormatLinearPCM])
        check(reader.canAdd(output))
        reader.add(output)
        check(reader.startReading())
        guard let buffer = output.copyNextSampleBuffer() else { fatalError("no audio samples") }
        check(CMSampleBufferGetNumSamples(buffer) > 0)
        reader.cancelReading()
        print("duration=\(seconds) audio PCM sample count=\(CMSampleBufferGetNumSamples(buffer))")
        let frames = AVAssetImageGenerator(asset: media.asset)
        frames.maximumSize = CGSize(width: 320, height: 180)
        frames.requestedTimeToleranceBefore = CMTime(seconds: 0.5, preferredTimescale: 600)
        frames.requestedTimeToleranceAfter = frames.requestedTimeToleranceBefore
        for t in [0.0, seconds * 0.8, 1.0] {
            let (image, at) = try await frames.image(at: CMTime(seconds: t, preferredTimescale: 600))
            check(image.width > 0 && image.height > 0 && abs(at.seconds - t) <= 0.6)
            print("image at \(at.seconds), size \(image.width)x\(image.height)")
        }
        if let fixture {
            media.cancel()
            let count = fixture.queue.sync { fixture.reads }
            try await Task.sleep(nanoseconds: 500_000_000)
            check(fixture.queue.sync {
                fixture.closed && fixture.reads == count && count > 0 && fixture.largest <= InlineRange.limit
            })
        }
    }

    @MainActor
    static func main() async {
        do {
            try locations()
            try ranges()
            try windowsAndHeaders()
            try await assetPolicy()
            print("InlineMedia offline checks passed")
            if CommandLine.arguments.dropFirst().elementsEqual(["--caminandes"]) {
                try await caminandes()
                print("Caminandes frames and seek passed")
            } else if CommandLine.arguments.count == 3 && CommandLine.arguments[1] == "--file" {
                try await caminandes(file: CommandLine.arguments[2])
                print("Local fixture frames, seek, audio and cancellation passed")
            } else {
                check(CommandLine.arguments.count == 1)
            }
        } catch let error as InlineMediaError {
            fatalError("InlineMediaTests: \(error.rawValue)")
        } catch {
            fatalError("InlineMediaTests: AVFoundation failed")
        }
    }
}
