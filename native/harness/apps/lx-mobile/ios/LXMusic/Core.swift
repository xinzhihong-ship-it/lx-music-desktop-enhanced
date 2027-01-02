import AVFoundation
import MediaPlayer
import UIKit

/// What the player says about itself, see `said` in apps/lx-mobile/src/lib.rs.
struct Told: Decodable {
    struct Song: Decodable, Equatable {
        var id = "", title = "", artist = "", album: String?, liked = false
    }
    var song: Song?
    var playing = false, loading = false, here = true, mic = false
    var length: Double = 0, speed: Double = 100, at: Double = 0
    var art: UInt = 0, lists = 0
    var line: String?
    var dark = true, color = "", card = true, car = "auto", language = ""
    var title_lyric = false, unplug = true
    var asked: [String] = []
}

/// The player in Rust, and what iOS wants to know about music: who may be heard, the screen while it is
/// locked, keys of headsets and of steering wheels.
final class Core {
    static let shared = Core()
    private(set) var url: URL?
    private(set) var trouble = ""
    private(set) var now = Told()
    /// Who wants to know when something changed.
    var changed: [(Told) -> Void] = []
    var asked: (String) -> Void = { _ in }

    private let work = DispatchQueue(label: "lx.work", qos: .userInitiated)
    private var began = false, resume = false, recording = false
    private var shown: (art: UInt, cover: MPMediaItemArtwork?) = (0, nil)

    private static func text(_ answer: UnsafeMutablePointer<CChar>?) -> String {
        guard let answer else { return "" }
        defer { lx_free(answer) }
        return String(cString: answer)
    }
    /// `done` runs on the main queue once the page can be opened.
    func start(_ done: @escaping () -> Void) {
        if began { return done() }
        began = true
        listen()
        let files = FileManager.default
        let folder = { (kind: FileManager.SearchPathDirectory) in files.urls(for: kind, in: .userDomainMask)[0] }
        let data = folder(.applicationSupportDirectory), home = folder(.documentDirectory)
        try? files.createDirectory(at: data, withIntermediateDirectories: true)
        work.async { [self] in
            let answer = Self.text(lx_start(data.path, folder(.cachesDirectory).path, home.path, home.path))
            lx_folders("LX Music\n\(home.path)")
            #if targetEnvironment(simulator)
            // For verify_ios.mjs, which talks to the player like the page does.
            if ProcessInfo.processInfo.environment["LX_TELL_URL"] != nil { try? answer.write(to: data.appendingPathComponent("url"), atomically: true, encoding: .utf8) }
            #endif
            DispatchQueue.main.async {
                if answer.hasPrefix("!") { self.trouble = String(answer.dropFirst()) } else { self.url = URL(string: answer) }
                done()
            }
            guard !answer.hasPrefix("!") else { return }
            Thread(block: follow).start()
        }
    }
    private func follow() {
        let reader = JSONDecoder()
        var fresh = true
        while true {
            autoreleasepool {
                let news = Self.text(lx_state(20_000, fresh))
                fresh = false
                guard !news.isEmpty else { return }
                do {
                    let told = try reader.decode(Told.self, from: Data(news.utf8))
                    DispatchQueue.main.async { self.take(told) }
                } catch { NSLog("LX Music: %@", "\(error)") }
            }
        }
    }
    func say(_ texts: String...) -> [String] {
        Self.text(lx_say(Locale.preferredLanguages.first ?? "", texts.joined(separator: "\n"))).components(separatedBy: "\n")
    }
    func browse(_ list: String, _ done: @escaping ([[String: Any]]) -> Void) {
        work.async {
            let all = (try? JSONSerialization.jsonObject(with: Data(Self.text(lx_browse(list)).utf8))) as? [[String: Any]]
            DispatchQueue.main.async { done(all ?? []) }
        }
    }
    func choose(_ id: String) { run { lx_play(id) } }
    func send(_ command: String) { run { lx_act(command) } }
    func sound(_ on: Bool) {
        // Sound that begins on the locked screen needs the session first.
        if on { try? AVAudioSession.sharedInstance().setActive(true) }
        run { lx_sound(on) }
    }
    // Serialize with the music controls. A video interrupted by a call does not resume the song.
    func quietForVideo(_ id: String, browser: Bool, _ done: @escaping (Bool) -> Void) {
        resume = false
        work.async {
            let quiet = lx_inline_pause_music(id, browser)
            DispatchQueue.main.async { done(quiet) }
        }
    }
    func link(_ link: String) {
        guard let quoted = try? JSONSerialization.data(withJSONObject: ["cmd": "open-link", "link": link]) else { return }
        send(String(decoding: quoted, as: UTF8.self))
    }
    private func run(_ act: @escaping () -> UnsafeMutablePointer<CChar>?) {
        work.async {
            let answer = Self.text(act())
            if answer.hasPrefix("!") { NSLog("LX Music: %@", answer) }
        }
    }

    // ---- Who may be heard.

    private func listen() {
        let session = AVAudioSession.sharedInstance(), center = NotificationCenter.default
        try? session.setCategory(.playback, mode: .default)
        center.addObserver(forName: AVAudioSession.interruptionNotification, object: session, queue: .main) { [self] note in
            let kind = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
            if kind == .began {
                resume = now.playing && now.here
                if resume { sound(false) }
            } else if kind == .ended {
                let options = AVAudioSession.InterruptionOptions(rawValue: note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
                if resume, options.contains(.shouldResume) { sound(true) }
                resume = false
            }
        }
        center.addObserver(forName: AVAudioSession.routeChangeNotification, object: session, queue: .main) { [self] note in
            // Nobody wants the loudspeaker to go on in public.
            if note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue, now.playing, now.here { sound(false) }
        }
        center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: session, queue: .main) { [self] _ in
            try? session.setCategory(.playback, mode: .default)
            if now.playing { sound(false) }
        }
        let keys = MPRemoteCommandCenter.shared()
        let on = { (key: MPRemoteCommand, act: @escaping (MPRemoteCommandEvent) -> Void) -> Void in
            _ = key.addTarget { act($0); return .success }
        }
        on(keys.playCommand) { [self] _ in sound(true) }
        on(keys.pauseCommand) { [self] _ in sound(false) }
        on(keys.stopCommand) { [self] _ in sound(false) }
        on(keys.togglePlayPauseCommand) { [self] _ in sound(!now.playing) }
        on(keys.nextTrackCommand) { [self] _ in send(#"{"cmd":"next-track"}"#) }
        on(keys.previousTrackCommand) { [self] _ in send(#"{"cmd":"prev-track"}"#) }
        on(keys.changePlaybackPositionCommand) { [self] event in
            let to = (event as? MPChangePlaybackPositionCommandEvent)?.positionTime ?? 0
            send(#"{"cmd":"seek-ms","position_ms":\#(Int(max(0, to) * 1000))}"#)
        }
        on(keys.likeCommand) { [self] _ in link(now.song?.liked == true ? "lxmusic://player/uncollect" : "lxmusic://player/collect") }
    }
    /// The microphone for recordings of the player itself. The page asks for its own.
    func microphone(_ done: @escaping (Bool) -> Void) {
        AVAudioSession.sharedInstance().requestRecordPermission { ok in
            DispatchQueue.main.async {
                if ok { self.recording(true) }
                done(ok)
            }
        }
    }
    private func recording(_ on: Bool) {
        guard on != recording else { return }
        recording = on
        let session = AVAudioSession.sharedInstance()
        try? on ? session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker, .allowBluetoothA2DP]) : session.setCategory(.playback, mode: .default)
        try? session.setActive(true)
    }

    // ---- The locked screen.

    private func take(_ told: Told) {
        let old = now
        now = told
        if told.playing, told.here, !old.playing { try? AVAudioSession.sharedInstance().setActive(true) }
        if old.mic, !told.mic { recording(false) }
        if told.art != shown.art { shown = (told.art, told.art == 0 ? nil : cover()) }
        show()
        changed.forEach { $0(told) }
        told.asked.forEach(asked)
    }
    private func cover() -> MPMediaItemArtwork? {
        var w: UInt32 = 0, h: UInt32 = 0
        guard let points = lx_cover(&w, &h) else { return nil }
        let size = Int(w) * Int(h) * 4
        let data = Data(bytes: points, count: size) as CFData
        lx_free_cover(points, size)
        guard let from = CGDataProvider(data: data), let image = CGImage(width: Int(w), height: Int(h), bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: Int(w) * 4,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue), provider: from, decode: nil, shouldInterpolate: true, intent: .defaultIntent) else { return nil }
        let picture = UIImage(cgImage: image)
        return MPMediaItemArtwork(boundsSize: picture.size) { _ in picture }
    }
    private func show() {
        let center = MPNowPlayingInfoCenter.default(), keys = MPRemoteCommandCenter.shared()
        // Sound from a page has a card of its own.
        guard let song = now.song, now.here else {
            center.nowPlayingInfo = nil
            return
        }
        keys.likeCommand.isActive = song.liked
        // The sung line in place of the name, for screens that show nothing else.
        let line = now.title_lyric && now.playing ? now.line?.trimmingCharacters(in: .whitespaces) ?? "" : ""
        var about: [String: Any] = [
            MPMediaItemPropertyTitle: line.isEmpty ? song.title : line,
            MPMediaItemPropertyArtist: line.isEmpty ? song.artist : "\(song.title) - \(song.artist)",
            MPMediaItemPropertyAlbumTitle: song.album ?? "",
            MPMediaItemPropertyPlaybackDuration: now.length / 1000,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: now.at / 1000,
            MPNowPlayingInfoPropertyPlaybackRate: now.playing && !now.loading ? now.speed / 100 : 0,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: 1.0,
        ]
        if let cover = shown.cover { about[MPMediaItemPropertyArtwork] = cover }
        center.nowPlayingInfo = about
    }
}
