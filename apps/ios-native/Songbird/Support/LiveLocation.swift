import CoreLocation
import Observation
import SongbirdCore
import UIKit

/// Follows this device's location while it shares a live location (D-0318), and only then.
///
/// Every fix goes to the core (`liveLocationMoved`), which decides what to send: a move of
/// 15 m or more at least 10 s after the last, or the same place again every minute so the
/// others see it's still live. A minute's timer here re-hands the last fix for that heartbeat
/// when the device stands still (Core Location sends nothing then). Following stops when the
/// core answers that nothing is running here any more, or at the last share's end.
///
/// "When in use" permission is enough: a share starts with the app open, and the background
/// mode `location` with `allowsBackgroundLocationUpdates` keeps the updates coming once it's
/// put away, the blue indicator showing the person it's on.
@MainActor
@Observable
final class LiveLocationService: NSObject, CLLocationManagerDelegate {
    static let shared = LiveLocationService()

    /// This device's running shares, soonest end first (what the banner and bubbles ask).
    private(set) var shares: [LiveShare] = []
    /// The last fix, for "Accurate to N m" and distances on the live map.
    private(set) var fix: CLLocation?

    @ObservationIgnored private let manager = CLLocationManager()
    @ObservationIgnored private var heartbeat: Task<Void, Never>?
    @ObservationIgnored private var ending: Task<Void, Never>?
    @ObservationIgnored private var following = false

    override private init() {
        super.init()
        manager.delegate = self
        manager.desiredAccuracy = kCLLocationAccuracyNearestTenMeters
        manager.distanceFilter = 10
        manager.activityType = .other
        manager.pausesLocationUpdatesAutomatically = false
    }

    /// Whether the person has said no to location (the sheet then offers the settings).
    var denied: Bool {
        switch manager.authorizationStatus {
        case .denied, .restricted: true
        default: false
        }
    }

    /// Starts sharing in `chat` for `seconds` from the fix `at`; following starts with it.
    func start(chat: Data, at: CLLocation, seconds: UInt32) async -> Bool {
        let ok = await AppModel.shared.run { core in
            _ = try await core.startLiveLocation(
                chat: chat, lat: at.coordinate.latitude, lon: at.coordinate.longitude,
                accuracyM: Self.metres(at.horizontalAccuracy), seconds: seconds
            )
        }
        fix = at
        await refresh()
        return ok
    }

    /// Answers location request `request` (by `author`) in `chat` with a live location for
    /// `seconds` from the fix `at` (D-0325); following starts with it.
    func answer(chat: Data, author: Data, request: Data, at: CLLocation, seconds: UInt32) async -> Bool {
        let ok = await AppModel.shared.run { core in
            _ = try await core.answerLocationRequest(
                chat: chat, author: author, id: request, lat: at.coordinate.latitude, lon: at.coordinate.longitude,
                accuracyM: Self.metres(at.horizontalAccuracy), seconds: seconds, name: ""
            )
        }
        fix = at
        await refresh()
        return ok
    }

    func stop(_ id: Data) async {
        _ = await AppModel.shared.run { try await $0.stopLiveLocation(id: id) }
        await refresh()
    }

    func stopAll() async {
        _ = await AppModel.shared.run { try await $0.stopAllLiveLocations() }
        await refresh()
    }

    /// Reads what runs here from the core and follows (or stops following) to match: at launch,
    /// after a start or stop, and when a share ends.
    func refresh() async {
        guard let core = AppModel.shared.core else { return }
        shares = (try? await core.liveSharesHere()) ?? []
        if shares.isEmpty {
            pause()
            // The last share here ended: in the background, the app goes offline (D-0340).
            AppModel.shared.wentAwayIfAway()
        } else {
            follow()
        }
        ending?.cancel()
        if let next = shares.map(\.endsMs).min() {
            let wait = next > Times.nowMs ? next - Times.nowMs : 0
            ending = Task { [weak self] in
                try? await Task.sleep(for: .milliseconds(wait + 500))
                guard !Task.isCancelled else { return }
                await self?.refresh()
            }
        }
    }

    /// The share this device runs in `chat`, if any.
    func share(in chat: Data) -> LiveShare? { shares.first { $0.chat == chat } }

    private func follow() {
        guard !following else { return }
        following = true
        manager.allowsBackgroundLocationUpdates = true
        manager.showsBackgroundLocationIndicator = true
        manager.startUpdatingLocation()
        heartbeat?.cancel()
        heartbeat = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(60))
                guard !Task.isCancelled, let self, let fix = self.fix else { continue }
                await self.hand(fix)
            }
        }
    }

    private func pause() {
        guard following else { return }
        following = false
        heartbeat?.cancel()
        heartbeat = nil
        manager.stopUpdatingLocation()
        manager.allowsBackgroundLocationUpdates = false
    }

    /// Hands a fix to the core; at 0 shares running, following stops.
    private func hand(_ l: CLLocation) async {
        guard let core = AppModel.shared.core else { return }
        let running = (try? await core.liveLocationMoved(
            lat: l.coordinate.latitude, lon: l.coordinate.longitude, accuracyM: Self.metres(l.horizontalAccuracy)
        )) ?? 1
        if running == 0 || running != UInt32(shares.count) { await refresh() }
    }

    /// A fix's accuracy as the core takes it: metres, 0 unknown.
    static func metres(_ accuracy: CLLocationAccuracy) -> Double {
        accuracy.isFinite && accuracy > 0 ? min(accuracy, 100_000) : 0
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let l = locations.last, l.horizontalAccuracy >= 0 else { return }
        MainActor.assumeIsolated {
            fix = l
            Task { await hand(l) }
        }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        // A passing failure (no fix yet) keeps following; a refusal ends the shares here, as
        // the others would otherwise watch a place that no longer follows the person.
        guard (error as? CLError)?.code == .denied else { return }
        MainActor.assumeIsolated {
            Task {
                await stopAll()
                toast("Live location stopped: Songbird isn't allowed to use your location.")
            }
        }
    }
}
