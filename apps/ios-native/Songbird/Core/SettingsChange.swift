import SongbirdCore
import SwiftUI

extension AppModel {
    /// Changes the settings: shown at once, then kept and synced by the core; put back, with
    /// the reason said, if the core refuses (a server-side setting offline, say).
    func change(_ edit: (inout AppSettings) -> Void) {
        guard let core, var next = settings ?? Optional(core.settings()) else { return }
        let before = next
        edit(&next)
        guard next != before else { return }
        adopt(next)
        let wanted = next
        Task {
            if !(await run({ try await $0.setSettings(settings: wanted) })) { adopt(before) }
        }
    }

    /// A binding to one setting, for toggles and pickers.
    func setting<T: Equatable>(_ key: WritableKeyPath<AppSettings, T>, _ fallback: T) -> Binding<T> {
        Binding(
            get: { self.settings?[keyPath: key] ?? fallback },
            set: { value in self.change { $0[keyPath: key] = value } }
        )
    }
}
