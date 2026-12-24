import CoreGraphics
import Foundation

@main struct MapCameraTest {
    static func main() {
        let start = GeoPoint(lat: 48.2, lon: 16.3)
        for (z, factor, level) in [(12.0, 2.0, 13.0), (17.5, 2, 18), (2.5, 0.25, 2)] {
            let camera = MapCamera(center: start, zoom: z)
            let anchor = CGPoint(x: 80, y: -30)
            let at = camera.transformed(by: CGSize(width: -80, height: 30)).center
            let next = camera.transformed(by: CGSize(width: 4, height: 7), scale: factor, anchor: anchor)
            precondition(abs(next.zoom - level) < 1e-9)
            let (x, y) = WebMercator.project(at, next.zoom)
            let (cx, cy) = WebMercator.project(next.center, next.zoom)
            precondition(abs((x - cx) * 256 - 84) < 1e-6 && abs((y - cy) * 256 + 23) < 1e-6)
            precondition(camera.transformed(by: .zero, scale: factor).center == start)
            precondition(camera.transformed(by: .zero, scale: 0).zoom == z)
        }
    }
}
