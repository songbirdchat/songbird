import Foundation
import SongbirdCore
import Observation

/// The one core of the process (D-0190), started by the app delegate at launch, with or
/// without a screen, and its state for SwiftUI.
@MainActor
@Observable
final class CoreModel {
    static let shared = CoreModel()

    private(set) var state: CoreState = .starting
    /// Why the core couldn't start at all, if it couldn't.
    private(set) var startFailure: String?

    @ObservationIgnored private var core: SongbirdCore?
    @ObservationIgnored private var watching: Task<Void, Never>?

    private init() {}

    /// Starts the core once; later calls do nothing.
    func start() {
        guard core == nil, startFailure == nil else { return }
        do {
            let core = try SongbirdCore(start: KeychainVault(), config: Self.config())
            self.core = core
            state = core.state()
            watching = Task { [weak self] in
                for await state in core.states() {
                    self?.state = state
                }
            }
        } catch {
            startFailure = String(describing: error)
        }
    }

    /// Songbird's public servers, the vault and the store in Application Support (never
    /// backed up to iCloud: a restore elsewhere can't open them without this phone's Keychain
    /// key). Choosing another server is onboarding's (M2); the app group's container, shared
    /// with the notification extension, comes with it (M3).
    private static func config() throws -> CoreConfig {
        var dir = try FileManager.default.url(
            for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true
        ).appendingPathComponent("Songbird", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try dir.setResourceValues(values)
        // A development build of the core carries the Mac's LAN backend and its CA (D-0221);
        // every other build answers nil.
        if let dev = SongbirdCore.devConfig(dataDir: dir.path, media: true) {
            return dev
        }
        let domain = "songbird.chat"
        return CoreConfig(
            dataDir: dir.path,
            api: "https://api.\(domain)",
            apiName: "api.\(domain)",
            wsAddr: "ws.\(domain):443",
            wsName: "ws.\(domain)",
            billing: "https://billing.\(domain)",
            proxy: nil,
            contentRelay: "content.\(domain)",
            media: true,
            devCa: nil
        )
    }
}
