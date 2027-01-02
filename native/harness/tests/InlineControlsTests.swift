// swiftc apps/lx-mobile/ios/LXMusic/InlineControls.swift tests/InlineControlsTests.swift -o <test>
import Foundation
import CoreGraphics

@main
enum InlineControlsTests {
    static func main() {
        enum Interruption: Error { case stillBusy }
        var activity = InlineActivity()
        precondition(activity.suspended && !activity.allowStart { fatalError("background activation") })
        activity.foreground = true
        precondition(activity.allowStart { fatalError("not interrupted") })
        activity.interrupted = true
        activity.foreground = false
        precondition(!activity.allowStart { fatalError("background activation") })
        activity.foreground = true
        precondition(activity.suspended)
        precondition(!activity.allowStart { throw Interruption.stillBusy })
        precondition(activity.suspended)
        precondition(activity.allowStart {} && !activity.suspended)
        var intent = InlineIntent()
        intent.target(7)
        intent.target(2)
        intent.paused = true
        precondition(intent.nextSeek() == 2 && intent.paused)
        for second in 1...1000 {
            intent.target(Double(second))
            precondition(intent.nextSeek() == nil)
        }
        intent.paused = false
        intent.finishedSeek()
        precondition(intent.nextSeek() == 1000 && !intent.paused)
        intent.paused = true
        intent.finishedSeek()
        precondition(!intent.seeking && intent.nextSeek() == nil && intent.paused)

        let bounds = CGRect(x: 3, y: 2, width: 375, height: 667)
        var body: [String: [Double]] = ["viewport": [750, 1334], "rect": [-20, 60, 640, 360],
                                       "clip": [10, 120, 630, 800]]
        let placed = InlinePlacement(body, in: bounds)!
        precondition(placed.frame == CGRect(x: -7, y: 32, width: 320, height: 180))
        precondition(placed.clip == CGRect(x: 8, y: 62, width: 305, height: 150))
        body["clip"] = [50, 2000, 640, 360]
        precondition(InlinePlacement(body, in: bounds)!.clip.isNull)
        body["viewport"] = [667, 375]
        body["rect"] = [44, 0, 579, 354]
        body["clip"] = [0, 0, 667, 375]
        let rotated = InlinePlacement(body, in: CGRect(x: 0, y: 0, width: 667, height: 375))!
        precondition(rotated.clip == rotated.frame && rotated.frame.minX == 44 && rotated.clip.maxY == 354)
        for bad: [Double] in [[0, 1], [1], [.nan, 1], [1, .infinity], [1, 1]] {
            body["viewport"] = bad
            precondition(InlinePlacement(body, in: bounds) == nil)
        }
        print("InlineControls: latest target + pause/play, clipped, hidden, rotated and invalid geometry OK")
    }
}
