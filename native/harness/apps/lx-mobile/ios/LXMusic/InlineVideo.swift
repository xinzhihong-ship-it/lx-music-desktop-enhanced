import AVFoundation
import WebKit

// Called on the script thread. The URL and the opaque bytes never become WebKit messages.
private let inlineReply: LXVideoReply = { session, url, bytes, length, revoked in
    guard let session else { return }
    let id = String(cString: session)
    let address = url.map { String(cString: $0) }
    let key = length > 0 ? bytes.map { Data(bytes: $0, count: length) } : nil
    DispatchQueue.main.async {
        InlineVideo.received(id: id, url: address, key: key, revoked: revoked)
    }
}

/// Only the app's own top document may invoke the bridge. No address, credential,
/// request header or selected host is accepted from a web view.
@MainActor
final class InlineVideo: NSObject, WKScriptMessageHandlerWithReply {
    private static weak var active: InlineVideo?
    private weak var web: WKWebView?
    private var current: InlinePlayback?
    private var size = CGSize.zero
    private var activity = InlineActivity()
    private var musicPlaying = false
    private var observations: [NSObjectProtocol] = []

    func attach(_ web: WKWebView) {
        self.web = web
        let center = NotificationCenter.default
        let audio = AVAudioSession.sharedInstance()
        // In particular, changes to the audio route may be posted on a secondary thread.
        func observe(_ name: Notification.Name, _ source: AnyObject?, _ action: @escaping @MainActor (InlineVideo, Notification) -> Void) {
            observations.append(center.addObserver(forName: name, object: source, queue: .main) { [weak self] note in
                MainActor.assumeIsolated { if let self { action(self, note) } }
            })
        }
        observe(AVAudioSession.interruptionNotification, audio) { $0.interruption($1) }
        observe(AVAudioSession.routeChangeNotification, audio) { $0.route($1) }
        observe(AVAudioSession.mediaServicesWereResetNotification, nil) { host, _ in host.reset() }
        observe(UIApplication.didReceiveMemoryWarningNotification, nil) { host, _ in host.current?.fail("resourceLimit") }
    }
    deinit {
        for token in observations { NotificationCenter.default.removeObserver(token) }
    }

    func foreground(_ on: Bool) {
        activity.foreground = on
        current?.suspend(activity.suspended)
        if on { refreshLayout(); current?.report() }
    }
    private func allowStart() -> Bool {
        let wasInterrupted = activity.interrupted
        guard activity.allowStart(reactivate: { try AVAudioSession.sharedInstance().setActive(true) }) else { return false }
        if wasInterrupted { current?.suspend(false) }
        return true
    }
    func music(_ playing: Bool) {
        if playing && !musicPlaying { current?.pause() }
        musicPlaying = playing
    }
    private func interruption(_ note: Notification) {
        guard let raw = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
              let kind = AVAudioSession.InterruptionType(rawValue: raw) else { return }
        activity.interrupted = kind == .began
        current?.suspend(activity.suspended)
        if !activity.interrupted { current?.report() }
    }
    private func route(_ note: Notification) {
        if note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue {
            current?.pause()
        }
    }
    private func reset() {
        activity.interrupted = false
        current?.fail("audioReset")
    }

    func resize() {
        guard let web, size != web.bounds.size else { return }
        size = web.bounds.size
        refreshLayout()
    }
    func refreshLayout() {
        guard current != nil else { return }
        web?.evaluateJavaScript("window.dispatchEvent(new Event('resize'))", completionHandler: nil)
    }
    func close() { current?.stop() }

    fileprivate static func received(id: String, url: String?, key: Data?, revoked: Bool) {
        guard let p = active?.current, p.id == id else { return }
        if revoked { p.stop() }
        else if let url { p.start(url: url, key: key) }
        else { p.fail("sourceFailed") }
    }

    private func send(_ event: [String: Any]) {
        guard let id = event["session"] as? String, id == current?.id else { return }
        if let state = event["state"] as? String, state == "error" || state == "stopped" {
            current = nil
            if Self.active === self { Self.active = nil }
        }
        guard let data = try? JSONSerialization.data(withJSONObject: event) else { return }
        let json = String(decoding: data, as: UTF8.self)
        web?.evaluateJavaScript("window.dispatchEvent(new CustomEvent('lx-inline-state',{detail:\(json)}))", completionHandler: nil)
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage,
                               replyHandler: @escaping (Any?, String?) -> Void) {
        let origin = message.frameInfo.securityOrigin
        guard let web, web === message.webView, web.window != nil, message.frameInfo.isMainFrame,
              let home = Core.shared.url, origin.protocol == "http", origin.host == home.host,
              origin.port == home.port, message.frameInfo.request.url?.path == "/",
              web.url?.path == "/", web.url?.host == home.host, web.url?.port == home.port,
              let args = message.body as? [String: Any], let op = args["op"] as? String else {
            replyHandler(false, nil)
            return
        }
        replyHandler(handle(op, args, web), nil)
    }

    private func handle(_ op: String, _ a: [String: Any], _ web: WKWebView) -> Any {
        let page = a["page"] as? String ?? ""
        if op == "capabilities" {
            let ok = !page.isEmpty && page.utf8.count <= 65536 && !page.utf8.contains(0) && lx_inline_available(page)
            return ["available": ok, "protected": ok && InlineMedia.protectedAvailable, "prefetch": false]
        }
        guard let id = a["session"] as? String, id.utf8.count == 32,
              id.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else { return false }
        func number(_ key: String, _ range: ClosedRange<Double>) -> Double? {
            guard let n = a[key] as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID(),
                  n.doubleValue.isFinite, range.contains(n.doubleValue) else { return nil }
            return n.doubleValue
        }
        func flag(_ key: String) -> Bool? {
            guard let n = a[key] as? NSNumber, CFGetTypeID(n) == CFBooleanGetTypeID() else { return nil }
            return n.boolValue
        }
        if op == "open" {
            guard id != current?.id, page.utf8.count <= 65536, !page.utf8.contains(0),
                  let ref = a["ref"] as? String, ref.utf8.count <= 128, !ref.utf8.contains(0),
                  let encrypted = flag("protected"), !encrypted || InlineMedia.protectedAvailable,
                  let paused = flag("paused"), let muted = flag("muted"),
                  let at = number("at", 0...86400), let rate = number("rate", 0.5...2),
                  let volume = number("volume", 0...1), lx_inline_available(page), allowStart() else { return false }
            Self.active?.close()
            guard lx_inline_open(page, id, ref, encrypted, inlineReply) else { return false }
            var intent = InlineIntent()
            intent.paused = paused
            intent.muted = muted
            intent.volume = volume
            intent.rate = rate
            if at > 0 { intent.target(at) }
            Self.active = self
            current = InlinePlayback(id: id, intent: intent, behind: web) { [weak self] event in self?.send(event) }
            current?.report()
            return true
        }
        guard let p = current, id == p.id else { return false }
        switch op {
        case "stop": p.stop()
        case "state": p.report(requested: true)
        case "layout": p.layout(InlinePlacement(a, in: web.frame))
        case "pause": p.pause()
        case "play":
            guard allowStart() else { return false }
            p.play()
        case "seek":
            guard let value = number("value", 0...86400) else { return false }
            p.seek(value)
        case "rate":
            guard let value = number("value", 0.5...2) else { return false }
            p.rate(value)
        case "volume":
            guard let value = number("value", 0...1) else { return false }
            p.volume(value)
        case "muted":
            guard let value = flag("value") else { return false }
            p.mute(value)
        default: return false
        }
        return true
    }
}
