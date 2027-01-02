import UIKit
import WebKit

// WebKit retains message handlers for the lifetime of the view.
private final class VideoWindow: NSObject, WKScriptMessageHandler {
    weak var page: Page?
    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, let command = message.body as? String else { return }
        page?.videoWindow(command, from: message.frameInfo.request.url)
    }
}

/// The page of the player, and what a page cannot do by itself.
final class Page: UIViewController, WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate {
    private var web: WKWebView!
    let inline = InlineVideo()
    private let wheel = UIActivityIndicatorView(style: .medium)
    private var ready = false, waiting: [String] = []
    private var saved: [ObjectIdentifier: URL] = [:]
    private var light = false, hideBar = false
    /// The theme is dark; what the page shows is dark or light whatever the theme is, or follows it.
    private var dark = true, darkPage: Bool?

    static func quote(_ text: String) -> String {
        String(decoding: (try? JSONSerialization.data(withJSONObject: text, options: .fragmentsAllowed)) ?? Data("\"\"".utf8), as: UTF8.self)
    }
    override var prefersStatusBarHidden: Bool { hideBar }
    override var prefersHomeIndicatorAutoHidden: Bool { hideBar }
    fileprivate func videoWindow(_ command: String, from url: URL?) {
        guard own(url), command == "video-enter" || command == "video-exit" else { return }
        hideBar = command == "video-enter"
        setNeedsStatusBarAppearanceUpdate()
        setNeedsUpdateOfHomeIndicatorAutoHidden()
        run("dispatchEvent(new CustomEvent('lx-window-fullscreen',{detail:\(hideBar)}))")
    }
    override var preferredStatusBarStyle: UIStatusBarStyle { light ? .darkContent : .lightContent }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 0.11, green: 0.11, blue: 0.118, alpha: 1)
        let how = WKWebViewConfiguration(), version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? ""
        // An iPad calls itself a Mac and says nothing of its system, and older ones get a page of their own.
        how.applicationNameForUserAgent = "Version/\(UIDevice.current.systemVersion) LXMusicApp/\(version)"
        how.allowsInlineMediaPlayback = true
        how.mediaTypesRequiringUserActionForPlayback = []
        let video = VideoWindow()
        video.page = self
        how.userContentController.add(video, name: "lxVideoWindow")
        how.userContentController.addScriptMessageHandler(inline, contentWorld: .page, name: "lxInlineVideo")
        web = WKWebView(frame: view.bounds, configuration: how)
        inline.attach(web)
        web.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        web.navigationDelegate = self
        web.uiDelegate = self
        web.isOpaque = false
        web.backgroundColor = .clear
        web.scrollView.backgroundColor = .clear
        web.underPageBackgroundColor = .clear
        // The page leaves room for the bars itself.
        web.scrollView.contentInsetAdjustmentBehavior = .never
        web.scrollView.bounces = false
        web.allowsLinkPreview = false
        if #available(iOS 16.4, *) { web.isInspectable = false }
        // The first start after an update can take seconds.
        wheel.color = .lightGray
        wheel.center = CGPoint(x: view.bounds.midX, y: view.bounds.midY)
        wheel.autoresizingMask = [.flexibleTopMargin, .flexibleBottomMargin, .flexibleLeftMargin, .flexibleRightMargin]
        wheel.startAnimating()
        view.addSubview(wheel)
        view.addSubview(web)
        let back = UIScreenEdgePanGestureRecognizer(target: self, action: #selector(goBack))
        back.edges = .left
        view.addGestureRecognizer(back)

        Core.shared.changed.append { [weak self] in self?.take($0) }
        Core.shared.asked = { [weak self] in self?.wish($0) }
        Core.shared.start {}
        load()
    }
    /// The player may still be starting.
    private func load() {
        if let url = Core.shared.url {
            openLocalPage(url)
        } else if !Core.shared.trouble.isEmpty {
            web.loadHTMLString("<meta name=viewport content='width=device-width'><body style='background:#1c1c1e;color:#ddd;font:16px -apple-system;padding:80px 24px'>LX Music 无法启动<br><br><span id=e></span></body>", baseURL: nil)
            run("document.getElementById('e').textContent=\(Self.quote(Core.shared.trouble))")
        } else {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { self.load() }
        }
    }
    // The first fetch must see this launch's cookie, including just after a
    // clean install. Use WebKit's own cookie store and wait for its completion
    // before loading the page. Never inject the credential into JavaScript.
    private func openLocalPage(_ url: URL) {
        guard url.scheme == "http", url.host == "127.0.0.1", url.path == "/",
              var components = URLComponents(url: url, resolvingAgainstBaseURL: false),
              let token = components.queryItems?.first(where: { $0.name == "token" })?.value,
              UUID(uuidString: token) != nil else {
            web.load(URLRequest(url: url))
            return
        }
        components.query = nil
        let fields = ["Set-Cookie": "lx_token=\(token); Path=/; HttpOnly; SameSite=Strict"]
        guard let home = components.url,
              let cookie = HTTPCookie.cookies(withResponseHeaderFields: fields, for: home).first,
              cookie.isHTTPOnly, cookie.sameSitePolicy?.rawValue.lowercased() == "strict" else {
            // Retain the server's sign-in redirect on systems that cannot construct it.
            web.load(URLRequest(url: url))
            return
        }
        web.configuration.websiteDataStore.httpCookieStore.setCookie(cookie) { [weak self] in
            self?.web.load(URLRequest(url: home, cachePolicy: .reloadIgnoringLocalCacheData))
        }
    }
    func run(_ script: String) {
        if ready { web.evaluateJavaScript(script) } else { waiting.append(script) }
    }
    func wake() {
        // The connections of the page did not outlive a long sleep.
        if ready { run("typeof load==='function'&&load()") }
    }
    @objc private func goBack(_ gesture: UIScreenEdgePanGestureRecognizer) {
        if gesture.state == .ended, gesture.translation(in: view).x > 50 { run(hideBar ? "dispatchEvent(new Event('lx-video-back'))" : "typeof phoneBack==='function'&&phoneBack()") }
    }
    private func take(_ told: Told) {
        inline.music(told.playing && told.here)
        dark = told.dark
        tone()
        if let color = UInt32(told.color.dropFirst().prefix(6), radix: 16), told.color.count == 7 {
            view.backgroundColor = UIColor(red: CGFloat(color >> 16) / 255, green: CGFloat(color >> 8 & 255) / 255, blue: CGFloat(color & 255) / 255, alpha: 1)
        }
        // While driving nobody touches the screen to keep it on.
        drives = told.car == "on"
        bright()
    }
    /// What keeps the screen on: the road, and the lyrics page if the user wants that.
    private var drives = false, reads = false
    private func bright() { UIApplication.shared.isIdleTimerDisabled = drives || reads }
    /// Light signs on what is dark, and the other way round.
    private func tone() {
        if light == (darkPage ?? dark) {
            light = !light
            setNeedsStatusBarAppearanceUpdate()
        }
    }
    /// What the page asks for, see `phoneNeeds` and `phoneBars`.
    private func wish(_ what: String) {
        if what.hasPrefix("bars-") {
            darkPage = what == "bars-theme" ? nil : what == "bars-dark"
            return tone()
        }
        if what.hasPrefix("bright-") {
            reads = what == "bright-on"
            return bright()
        }
        guard what.hasPrefix("need-") else { return }
        let what = String(what.dropFirst(5)), answer = { (ok: Bool) in self.run("phoneSays(\(Self.quote(what)),\(ok))") }
        if what == "microphone" { Core.shared.microphone(answer) } else { answer(what.contains("files")) }
    }

    // ---- The page.

    private func own(_ url: URL?) -> Bool {
        guard let url, let home = Core.shared.url else { return false }
        return url.scheme == "http" && url.host == home.host && url.port == home.port
    }
    func webView(_ web: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        inline.close()
        reads = false
        bright()
    }
    func webView(_ web: WKWebView, didFinish navigation: WKNavigation!) {
        ready = true
        wheel.stopAnimating()
        waiting.forEach { web.evaluateJavaScript($0) }
        waiting = []
    }
    func webView(_ web: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler decide: @escaping (WKNavigationActionPolicy) -> Void) {
        let url = action.request.url
        if action.shouldPerformDownload { return decide(own(url) ? .download : .cancel) }
        if own(url) || url?.scheme == "about" || action.targetFrame?.isMainFrame == false { return decide(.allow) }
        decide(.cancel)
        outside(url)
    }
    private func outside(_ url: URL?) {
        guard let url else { return }
        if ["http", "https", "mailto"].contains(url.scheme) { return UIApplication.shared.open(url) }
        // A video this device cannot decode goes to VLC, or else to where VLC is.
        guard url.scheme == "vlc-x-callback" else { return }
        UIApplication.shared.open(url) { done in
            if !done, let shop = URL(string: "https://apps.apple.com/app/id650377962") { UIApplication.shared.open(shop) }
        }
    }
    func webView(_ web: WKWebView, createWebViewWith how: WKWebViewConfiguration, for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        outside(action.request.url)
        return nil
    }
    func webView(_ web: WKWebView, decidePolicyFor answer: WKNavigationResponse, decisionHandler decide: @escaping (WKNavigationResponsePolicy) -> Void) {
        let named = (answer.response as? HTTPURLResponse)?.value(forHTTPHeaderField: "Content-Disposition") ?? ""
        decide(named.hasPrefix("attachment") || !answer.canShowMIMEType ? .download : .allow)
    }
    func webViewWebContentProcessDidTerminate(_ web: WKWebView) {
        inline.close()
        // The system took its memory back. The music went on, the page begins again.
        hideBar = false
        setNeedsStatusBarAppearanceUpdate()
        setNeedsUpdateOfHomeIndicatorAutoHidden()
        ready = false
        reads = false
        bright()
        wheel.startAnimating()
        load()
    }
    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        inline.refreshLayout()
    }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        inline.resize()
    }
    func webView(_ web: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        // A download ends the navigation too.
        guard (error as NSError).domain == NSURLErrorDomain else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { self.load() }
    }
    func webView(_ web: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin, initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType, decisionHandler decide: @escaping (WKPermissionDecision) -> Void) {
        decide(origin.host == Core.shared.url?.host && (type == .microphone || type == .camera) ? .grant : .deny)
    }

    // ---- Files that the page gives out, such as a list or the settings.

    func webView(_ web: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) { download.delegate = self }
    func webView(_ web: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) { download.delegate = self }
    func download(_ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename name: String, completionHandler done: @escaping (URL?) -> Void) {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent(name)
        saved[ObjectIdentifier(download)] = file
        done(file)
    }
    func downloadDidFinish(_ download: WKDownload) {
        guard let file = saved.removeValue(forKey: ObjectIdentifier(download)) else { return }
        let share = UIActivityViewController(activityItems: [file], applicationActivities: nil)
        share.popoverPresentationController?.sourceView = view
        share.popoverPresentationController?.sourceRect = CGRect(x: view.bounds.midX, y: view.bounds.midY, width: 1, height: 1)
        share.completionWithItemsHandler = { _, _, _, _ in try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
        present(share, animated: true)
    }
    func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        saved[ObjectIdentifier(download)] = nil
        let text = Core.shared.say("没有保存成功：{}")[0].replacingOccurrences(of: "{}", with: error.localizedDescription)
        run("toast(\(Self.quote(text)))")
    }
}
