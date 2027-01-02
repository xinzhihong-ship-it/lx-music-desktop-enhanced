import Foundation
import CoreGraphics

/// An interruption may never send .ended. Only a foreground request can retry.
/// Passing this gate does not cause playback. The last pause still applies.
struct InlineActivity {
    var foreground = false
    var interrupted = false
    var suspended: Bool { !foreground || interrupted }

    mutating func allowStart(reactivate: () throws -> Void) -> Bool {
        guard foreground else { return false }
        guard interrupted else { return true }
        do { try reactivate() } catch { return false }
        interrupted = false
        return true
    }
}

/// The user's choices survive a slow open and a seek. Nothing else starts playback.
struct InlineIntent {
    var paused = false, muted = false
    var rate = 1.0, volume = 1.0
    var pending: Double?
    private(set) var seeking = false

    mutating func target(_ seconds: Double) { pending = seconds }

    mutating func nextSeek() -> Double? {
        guard !seeking, let seconds = pending else { return nil }
        pending = nil
        seeking = true
        return seconds
    }
    mutating func finishedSeek() { seeking = false }
}

/// The video is a sibling below WebKit. Clip the picture without resizing the film when
/// only part of the original rectangle is visible inside a scroll view.
struct InlinePlacement {
    let frame: CGRect, clip: CGRect
    init?(_ message: [String: Any], in bounds: CGRect) {
        func numbers(_ key: String, _ count: Int) -> [CGFloat]? {
            guard let a = message[key] as? [Double], a.count == count,
                  a.allSatisfy({ $0.isFinite && abs($0) <= 100000 }) else { return nil }
            return a.map { CGFloat($0) }
        }
        guard let port = numbers("viewport", 2), port[0] >= 1, port[1] >= 1,
              let rect = numbers("rect", 4), let visible = numbers("clip", 4) else { return nil }
        let sx = bounds.width / port[0], sy = bounds.height / port[1]
        guard sx > 0, sy > 0, sx <= 8, sy <= 8 else { return nil }
        func convert(_ r: [CGFloat]) -> CGRect {
            CGRect(x: bounds.minX + r[0] * sx, y: bounds.minY + r[1] * sy,
                   width: max(0, r[2]) * sx, height: max(0, r[3]) * sy)
        }
        let full = convert(rect)
        guard full.width <= 16384, full.height <= 16384 else { return nil }
        frame = full
        clip = full.intersection(convert(visible)).intersection(bounds)
    }
}
