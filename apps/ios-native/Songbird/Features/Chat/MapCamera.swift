import CoreGraphics
import Foundation

/// A place on Earth, in degrees.
struct GeoPoint: Equatable, Sendable {
    var lat: Double
    var lon: Double
}

/// Web Mercator, as `crates/app-core/src/maps.rs` has it: tile coordinates at zoom `z`.
enum WebMercator {
    /// Tile size in points.
    static let tile: Double = 256

    static func project(_ p: GeoPoint, _ z: Double) -> (x: Double, y: Double) {
        let n = pow(2, z)
        let lat = min(max(p.lat, -85.051_128), 85.051_128) * .pi / 180
        let x = (p.lon + 180) / 360 * n
        let y = (1 - log(tan(lat) + 1 / cos(lat)) / .pi) / 2 * n
        return (x, y)
    }

    /// The inverse of `project`.
    static func unproject(_ x: Double, _ y: Double, _ z: Double) -> GeoPoint {
        let n = pow(2, z)
        let lon = x / n * 360 - 180
        let lat = atan(sinh(.pi * (1 - 2 * y / n))) * 180 / .pi
        return GeoPoint(lat: lat, lon: lon)
    }
}

/// Zoom around the previous midpoint of the touches and move it by the pan delta.
/// Always use the actual scale after clamping so the map stays still at either limit.
struct MapCamera {
    let center: GeoPoint
    let zoom: Double

    func transformed(by pan: CGSize, scale: Double = 1, anchor: CGPoint = .zero) -> Self {
        guard scale.isFinite, scale > 0 else { return self }
        let level = min(18, max(2, zoom + log2(scale)))
        let shift = 1 - exp2(level - zoom)
        let dx = pan.width + anchor.x * shift
        let dy = pan.height + anchor.y * shift
        guard dx != 0 || dy != 0 else { return Self(center: center, zoom: level) }
        let (x, y) = WebMercator.project(center, level)
        let n = exp2(level)
        let point = WebMercator.unproject(
            min(n, max(0, x - dx / WebMercator.tile)),
            min(n, max(0, y - dy / WebMercator.tile)), level)
        return Self(center: point, zoom: level)
    }
}
