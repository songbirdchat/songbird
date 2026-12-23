import CoreLocation
import Observation

/// This device's location, found once when asked; never followed.
@MainActor
@Observable
final class LocationFinder: NSObject, CLLocationManagerDelegate {
    enum State: Equatable { case idle, finding, denied, failed, found(lat: Double, lon: Double, accuracy: Double) }
    private(set) var state: State = .idle
    @ObservationIgnored private let manager = CLLocationManager()
    @ObservationIgnored private var waiting: [CheckedContinuation<State, Never>] = []
    @ObservationIgnored private var deadline: Task<Void, Never>?

    /// `accuracy`: how precise a fix is asked for (a place on a map needs about a hundred metres).
    init(accuracy: CLLocationAccuracy = kCLLocationAccuracyNearestTenMeters) {
        super.init()
        manager.delegate = self
        manager.desiredAccuracy = accuracy
    }

    func find() {
        state = .finding
        switch manager.authorizationStatus {
        case .notDetermined: manager.requestWhenInUseAuthorization()
        case .denied, .restricted: settle(.denied)
        default: request()
        }
    }

    /// One fix, now: the answer once there is one (found, denied or failed). The system asks the
    /// person's permission the first time, with no deadline; a fix that hasn't come 30 s after
    /// it's asked for is none.
    func locate() async -> State {
        await withCheckedContinuation { c in
            waiting.append(c)
            if state != .finding { find() }
        }
    }

    private func request() {
        manager.requestLocation()
        deadline?.cancel()
        deadline = Task { [weak self] in
            try? await Task.sleep(for: .seconds(30))
            guard !Task.isCancelled, let self, self.state == .finding else { return }
            self.settle(.failed)
        }
    }

    private func settle(_ answer: State) {
        state = answer
        deadline?.cancel()
        deadline = nil
        let resumed = waiting
        waiting = []
        for c in resumed { c.resume(returning: answer) }
    }

    nonisolated func locationManagerDidChangeAuthorization(_ changed: CLLocationManager) {
        let status = changed.authorizationStatus
        MainActor.assumeIsolated {
            guard state == .finding else { return }
            switch status {
            case .authorizedWhenInUse, .authorizedAlways: request()
            case .denied, .restricted: settle(.denied)
            default: break
            }
        }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let l = locations.last, CLLocationCoordinate2DIsValid(l.coordinate),
              l.horizontalAccuracy >= 0, abs(l.timestamp.timeIntervalSinceNow) <= 30 else {
            MainActor.assumeIsolated { if state == .finding { settle(.failed) } }
            return
        }
        let found = State.found(lat: l.coordinate.latitude, lon: l.coordinate.longitude, accuracy: l.horizontalAccuracy)
        MainActor.assumeIsolated { settle(found) }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        let denied = (error as? CLError)?.code == .denied
        MainActor.assumeIsolated {
            guard state == .finding else { return }
            settle(denied ? .denied : .failed)
        }
    }
}
