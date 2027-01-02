import UIKit

@main
final class App: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        Core.shared.start {}
        return true
    }
    func applicationWillTerminate(_ application: UIApplication) { lx_stop() }
}

/// The window on the phone.
final class PhoneScene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private let page = Page()

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = page
        window.makeKeyAndVisible()
        self.window = window
        open(options.urlContexts)
    }
    func scene(_ scene: UIScene, openURLContexts all: Set<UIOpenURLContext>) { open(all) }
    private func open(_ all: Set<UIOpenURLContext>) {
        for link in all.map(\.url) where link.scheme == "lxmusic" { page.run("openLink({value:\(Page.quote(link.absoluteString))})") }
    }
    func sceneWillEnterForeground(_ scene: UIScene) { page.wake() }
    func sceneWillResignActive(_ scene: UIScene) { page.inline.foreground(false) }
    func sceneDidEnterBackground(_ scene: UIScene) { page.inline.foreground(false) }
    func sceneDidBecomeActive(_ scene: UIScene) { page.inline.foreground(true) }
    func sceneDidDisconnect(_ scene: UIScene) { page.inline.close() }
}
