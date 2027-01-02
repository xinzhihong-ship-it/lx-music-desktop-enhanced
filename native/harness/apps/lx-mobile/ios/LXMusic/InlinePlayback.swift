import AVFoundation
import UIKit
import WebKit

/// A single player item, its picture, and all observations belong to one session.
@MainActor
final class InlinePlayback {
    let id: String
    private var intent: InlineIntent
    private let send: ([String: Any]) -> Void
    private let screen = UIView()
    private weak var web: WKWebView?
    private let picture = AVPlayerLayer()
    private var media: InlineMedia?
    private var player: AVPlayer?
    private var ready: NSKeyValueObservation?, transport: NSKeyValueObservation?
    private var loaded: NSKeyValueObservation?
    private var readAhead = InlineReadAhead()
    private var tick: Any?, notices: [NSObjectProtocol] = []
    private var timeout: DispatchWorkItem?
    private var ended = false, closed = false, suspended = false
    private var endReported = false
    private var audioTurn = 0
    private var intentApplied = false
    private var triedBufferedStart = false
    private var lastPosition = 0.0, duration = 0.0, buffered = 0.0

    init(id: String, intent: InlineIntent, behind web: WKWebView, send: @escaping ([String: Any]) -> Void) {
        self.id = id
        self.web = web
        self.intent = intent
        self.send = send
        screen.isUserInteractionEnabled = false
        screen.clipsToBounds = true
        screen.backgroundColor = .black
        screen.isHidden = true
        screen.layer.addSublayer(picture)
        picture.videoGravity = .resizeAspect
        web.superview?.insertSubview(screen, belowSubview: web)
        let work = DispatchWorkItem { [weak self] in self?.fail("timeout") }
        timeout = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 30, execute: work)
    }

    func layout(_ area: InlinePlacement?) {
        guard let area, !area.clip.isNull, !area.clip.isEmpty else {
            screen.isHidden = true
            return
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        screen.frame = area.clip
        picture.frame = area.frame.offsetBy(dx: -area.clip.minX, dy: -area.clip.minY)
        screen.isHidden = false
        CATransaction.commit()
    }

    func start(url: String, key: Data?) {
        guard !closed, media == nil else { return }
        let source: InlineMedia
        do {
            source = try InlineMedia(url: url, key: key, allowHost: { [id] host in
                lx_inline_allows(id, host)
            }, failure: { [weak self] code in
                DispatchQueue.main.async {
                    self?.fail(InlineMediaError(rawValue: code)?.rawValue ?? "network")
                }
            })
        } catch {
            fail((error as? InlineMediaError)?.rawValue ?? "badSource")
            return
        }
        media = source
        let item = AVPlayerItem(asset: source.asset)
        item.preferredForwardBufferDuration = 4
        let p = AVPlayer(playerItem: item)
        p.allowsExternalPlayback = false
        p.actionAtItemEnd = .pause
        p.volume = Float(intent.volume)
        p.isMuted = intent.muted
        player = p
        picture.player = p

        // AVFoundation can call us on another queue. Old observations cannot target another item.
        ready = item.observe(\.status, options: [.initial, .new]) { [weak self] _, _ in
            DispatchQueue.main.async { self?.itemChanged() }
        }
        transport = p.observe(\.timeControlStatus, options: [.new]) { [weak self] _, _ in
            DispatchQueue.main.async { self?.report() }
        }
        loaded = item.observe(\.loadedTimeRanges, options: [.new]) { [weak self] _, _ in
            // A fast source fills the whole movie between two periodic callbacks.
            // Keep this local and do not post a WebKit message for each block.
            DispatchQueue.main.async { self?.measure() }
        }
        tick = p.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 4), queue: .main) { [weak self] _ in
            DispatchQueue.main.async { self?.report() }
        }
        let center = NotificationCenter.default
        notices.append(center.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object: item, queue: .main) { [weak self] _ in
            DispatchQueue.main.async { self?.finish() }
        })
        notices.append(center.addObserver(forName: .AVPlayerItemFailedToPlayToEndTime, object: item, queue: .main) { [weak self] _ in
            DispatchQueue.main.async { self?.fail("decode") }
        })
        report()
    }

    private func itemChanged() {
        guard !closed, let item = player?.currentItem else { return }
        switch item.status {
        case .failed: fail("decode")
        case .readyToPlay:
            timeout?.cancel()
            timeout = nil
            apply()
        default: report()
        }
    }

    private func finish() {
        guard !closed, !ended, !intent.seeking, intent.pending == nil, !suspended, !intent.paused else { return }
        measure()
        // An end notification queued just before seeking back isn't the end of this play.
        guard duration == 0 || lastPosition + 0.25 >= duration else { return }
        ended = true
        pause()
    }

    /// Exactly one seek at a time. During it newer targets replace each other.
    private func apply() {
        guard !closed, let p = player, let item = p.currentItem, item.status == .readyToPlay,
              !intent.seeking, !suspended else { report(); return }
        if let requested = intent.nextSeek() {
            p.pause()
            audioTurn += 1
            intentApplied = false
            let end = item.duration.seconds
            let target = end.isFinite && end > 0 ? min(requested, end) : requested
            let tolerance = CMTime(value: 1, timescale: 20)
            p.seek(to: CMTime(seconds: target, preferredTimescale: 600), toleranceBefore: tolerance, toleranceAfter: tolerance) { [weak self] done in
                DispatchQueue.main.async {
                    guard let self, !self.closed else { return }
                    self.intent.finishedSeek()
                    if !done && self.intent.pending == nil { return self.fail("seekFailed") }
                    self.apply()
                }
            }
        } else if !intent.paused && !ended && !intentApplied {
            // LX music must actually relinquish audio before the first frame can be audible.
            intentApplied = true
            audioTurn += 1
            acquireSound(audioTurn)
        }
        report()
    }

    // The browser engine can play here or only on a different device. The player
    // command and the local HTML audio element both have to yield before AVPlayer starts.
    private func wantsSound(_ turn: Int) -> Bool {
        !closed && turn == audioTurn && !intent.paused && !suspended
    }
    private func acquireSound(_ turn: Int) {
        guard let web else { return fail("audio") }
        let ticket = Page.quote("\(id).\(turn)")
        web.evaluateJavaScript("window.lxInlineAudio.prepare(\(Page.quote(id)),\(ticket))") { [weak self, weak web] value, _ in
            func settled(_ ok: Bool) {
                web?.evaluateJavaScript("window.lxInlineAudio.settled(\(ticket),\(ok))", completionHandler: nil)
            }
            guard let self, self.wantsSound(turn) else { settled(false); return }
            guard let browser = value as? Bool else { return self.fail("audio") }
            Core.shared.quietForVideo(self.id, browser: browser) { [weak self] ok in
                settled(ok)
                guard let self, self.wantsSound(turn) else { return }
                guard ok else { return self.fail("audio") }
                self.confirmSound(turn, remaining: 20)
            }
        }
    }
    private func confirmSound(_ turn: Int, remaining: Int) {
        guard wantsSound(turn) else { return }
        guard let web else { return fail("audio") }
        web.evaluateJavaScript("window.lxInlineAudio.quiet()") { [weak self] value, _ in
            guard let self, self.wantsSound(turn) else { return }
            guard let quiet = value as? Bool else { return self.fail("audio") }
            if !quiet {
                guard remaining > 0 else { return self.fail("audio") }
                DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(50)) { [weak self] in
                    self?.confirmSound(turn, remaining: remaining - 1)
                }
                return
            }
            do { try AVAudioSession.sharedInstance().setActive(true) }
            catch { return self.fail("audio") }
            self.triedBufferedStart = false
            self.player?.rate = Float(self.intent.rate)
            self.report()
        }
    }

    func play() {
        guard !suspended, !closed else { return }
        if ended { ended = false; intent.target(0) }
        intent.paused = false
        apply()
    }
    func pause() {
        audioTurn += 1
        intentApplied = false
        intent.paused = true
        player?.pause()
        report()
    }
    func suspend(_ value: Bool) {
        if value {
            suspended = true
            pause()
        } else if suspended {
            suspended = false
            apply() // A deferred seek is OK. Playback needs another explicit play.
        }
    }
    func seek(_ seconds: Double) {
        ended = false
        intent.target(seconds)
        apply()
    }
    func rate(_ v: Double) {
        intent.rate = v
        if player?.rate ?? 0 > 0 { player?.rate = Float(v) }
        report()
    }
    func volume(_ v: Double) { intent.volume = v; player?.volume = Float(v); report() }
    func mute(_ v: Bool) { intent.muted = v; player?.isMuted = v; report() }

    private func measure() {
        guard let item = player?.currentItem else { return }
        let t = item.currentTime().seconds, d = item.duration.seconds
        if t.isFinite { lastPosition = max(0, t) }
        if d.isFinite, d > 0, d != duration {
            duration = d
            media?.setDuration(d)
        }
        var until = lastPosition
        for v in item.loadedTimeRanges {
            let range = v.timeRangeValue
            if range.start.seconds <= until + 0.05, range.end.seconds.isFinite { until = max(until, range.end.seconds) }
        }
        buffered = max(0, until - lastPosition)
        guard !closed, let player else { return }
        let seeking = intent.seeking || intent.pending != nil || item.status != .readyToPlay
        let waiting = player.timeControlStatus == .waitingToPlayAtSpecifiedRate
        if readAhead.update(seconds: buffered, paused: intent.paused, seeking: seeking,
                            suspended: suspended, waiting: waiting) {
            media?.holdReads(readAhead.held)
        }
        // AVPlayer may wait for a larger buffer than the loader deliberately
        // keeps. Use the data at this playhead once per wait, after audio handoff.
        if player.timeControlStatus == .playing { triedBufferedStart = false }
        if waiting, !triedBufferedStart, !suspended, !seeking, !intent.paused, !ended,
           intentApplied, player.rate > 0, buffered >= min(1, max(0.05, duration - lastPosition)) {
            triedBufferedStart = true
            player.playImmediately(atRate: Float(intent.rate))
        }
    }
    private var phase: String {
        if ended { return "ended" }
        guard let p = player, p.currentItem?.status == .readyToPlay, !intent.seeking, intent.pending == nil else { return "loading" }
        if intent.paused || suspended { return "paused" }
        return p.timeControlStatus == .playing ? "playing" : "loading"
    }
    private func event(_ state: String, error: String = "") {
        send(["session": id, "state": state, "error": error, "duration": duration, "position": lastPosition,
              "buffered": buffered, "rate": intent.rate, "volume": intent.volume, "muted": intent.muted, "paused": intent.paused])
    }
    func report(requested: Bool = false) {
        guard !closed else { return }
        if ended && endReported && !requested { return }
        endReported = ended
        measure()
        event(phase)
    }
    func fail(_ code: String) { stop(error: code) }
    func stop(error: String = "") {
        guard !closed else { return }
        closed = true
        timeout?.cancel()
        timeout = nil
        player?.isMuted = true
        player?.pause()
        intent.paused = true
        lx_inline_close(id)
        measure()
        ready?.invalidate()
        transport?.invalidate()
        loaded?.invalidate()
        for notice in notices { NotificationCenter.default.removeObserver(notice) }
        notices.removeAll()
        if let tick { player?.removeTimeObserver(tick) }
        tick = nil
        picture.player = nil
        player?.currentItem?.cancelPendingSeeks()
        media?.cancel()
        player?.replaceCurrentItem(with: nil)
        player = nil
        media = nil
        screen.removeFromSuperview()
        buffered = 0
        event(error.isEmpty ? "stopped" : "error", error: error)
    }
}
