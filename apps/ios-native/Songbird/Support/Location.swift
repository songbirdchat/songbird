import CoreLocation
import Observation

/// This device's location, found once when asked (MSG-17); never followed.
@MainActor
@Observable
final class LocationFinder: NSObject, CLLocationManagerDelegate {
    enum State: Equatable { case idle, finding, denied, failed, found(lat: Double, lon: Double, accuracy: Double) }
    private(set) var state: State = .idle
    @ObservationIgnored private let manager = CLLocationManager()

    override init() {
        super.init()
        manager.delegate = self
        manager.desiredAccuracy = kCLLocationAccuracyNearestTenMeters
    }

    func find() {
        state = .finding
        switch manager.authorizationStatus {
        case .notDetermined: manager.requestWhenInUseAuthorization()
        case .denied, .restricted: state = .denied
        default: manager.requestLocation()
        }
    }

    nonisolated func locationManagerDidChangeAuthorization(_ changed: CLLocationManager) {
        let status = changed.authorizationStatus
        MainActor.assumeIsolated {
            switch status {
            case .authorizedWhenInUse, .authorizedAlways: if state == .finding { manager.requestLocation() }
            case .denied, .restricted: state = .denied
            default: break
            }
        }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let l = locations.last else { return }
        let found = State.found(lat: l.coordinate.latitude, lon: l.coordinate.longitude, accuracy: l.horizontalAccuracy)
        MainActor.assumeIsolated { state = found }
    }

    nonisolated func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        MainActor.assumeIsolated { if case .found = state {} else { state = .failed } }
    }
}
