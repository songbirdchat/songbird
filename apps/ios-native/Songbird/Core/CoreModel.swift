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
            let core = try SongbirdCore(start: KeychainVault())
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
}
