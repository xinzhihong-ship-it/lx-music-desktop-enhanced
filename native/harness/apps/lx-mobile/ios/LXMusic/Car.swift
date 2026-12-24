import CarPlay
import UIKit

/// The screen of a car with CarPlay: the lists, their songs, and the picture of what plays. Apple only lets
/// apps on it that have its permission for sound (`com.apple.developer.carplay-audio`, see README). Without
/// it this is never called, and the car still shows the song and its keys.
final class CarScene: UIResponder, CPTemplateApplicationSceneDelegate {
    private var car: CPInterfaceController?
    private let lists = CPListTemplate(title: "LX Music", sections: [])
    private var count = -1

    func templateApplicationScene(_ scene: CPTemplateApplicationScene, didConnect car: CPInterfaceController) {
        self.car = car
        car.setRootTemplate(lists, animated: false, completion: nil)
        Core.shared.changed.append { [weak self] told in
            guard let self, self.car != nil, told.lists != self.count else { return }
            count = told.lists
            fill()
        }
        Core.shared.start { [weak self] in self?.fill() }
    }
    func templateApplicationScene(_ scene: CPTemplateApplicationScene, didDisconnectInterfaceController car: CPInterfaceController) {
        self.car = nil
        count = -1
    }
    private func fill() {
        Core.shared.browse("") { [self] all in
            let rows = all.map { list -> CPListItem in
                let id = list["id"] as? String ?? "", name = list["title"] as? String ?? ""
                let songs = Core.shared.say("{} 首")[0].replacingOccurrences(of: "{}", with: "\(list["songs"] ?? "")")
                let row = CPListItem(text: name, detailText: songs)
                row.accessoryType = .disclosureIndicator
                row.handler = { [weak self] _, done in self?.open(id, name); done() }
                return row
            }
            lists.updateSections([CPListSection(items: rows)])
        }
    }
    private func open(_ list: String, _ name: String) {
        Core.shared.browse(list) { [self] all in
            let rows = all.prefix(CPListTemplate.maximumItemCount).map { song -> CPListItem in
                let row = CPListItem(text: song["title"] as? String, detailText: song["sub"] as? String)
                let id = song["id"] as? String ?? ""
                row.handler = { [weak self] _, done in
                    Core.shared.choose(id)
                    self?.car?.pushTemplate(CPNowPlayingTemplate.shared, animated: true) { _, _ in }
                    done()
                }
                return row
            }
            car?.pushTemplate(CPListTemplate(title: name, sections: [CPListSection(items: Array(rows))]), animated: true) { _, _ in }
        }
    }
}
