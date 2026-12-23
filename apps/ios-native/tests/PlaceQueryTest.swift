import Foundation

@main struct PlaceQueryTest {
    static func main() {
        func input(_ value: String, zoom: Double = 16, moved: Bool = false,
                   browsing: Bool = false, fix: Bool = true) -> PlaceQuery {
            PlaceQuery(value, zoom: zoom, moved: moved, browsing: browsing, hasFix: fix)
        }

        precondition(!input("   ").active)
        precondition(!input(" 🌍 ").active)
        precondition(input("  Iași  ").text == "Iași")
        precondition(input(String(repeating: "Ș", count: 64)).valid)
        precondition(!input(String(repeating: "Ș", count: 65)).valid)
        precondition(input(String(repeating: "🌍", count: 32)).valid)
        precondition(!input(String(repeating: "🌍", count: 33)).valid)
        precondition(!input("Buc\u{0}urești").valid)
        precondition(input("Paris").near)
        precondition(!input("Paris", zoom: 7.99).near)
        precondition(!input("Paris", browsing: true).near)
        precondition(!input("Paris", fix: false).near)
        precondition(input("Paris", moved: true, browsing: true, fix: false).near)
        precondition(input("Paris", fix: false) != input("Paris", fix: true))
    }
}
