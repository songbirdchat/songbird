package chat.songbird.app.chat

fun main() {
    fun input(value: String, zoom: Double = 16.0, moved: Boolean = false,
              browsing: Boolean = false, fix: Boolean = true) =
        PlaceQuery.of(value, zoom, moved, browsing, fix)

    check(!input("   ").active)
    check(!input(" 🌍 ").active)
    check(input("  Iași  ").text == "Iași")
    check(input("Ș".repeat(64)).valid)
    check(!input("Ș".repeat(65)).valid)
    check(input("🌍".repeat(32)).valid)
    check(!input("🌍".repeat(33)).valid)
    check(!input("Buc\u0000urești").valid)
    check(input("Paris").near)
    check(!input("Paris", zoom = 7.99).near)
    check(!input("Paris", browsing = true).near)
    check(!input("Paris", fix = false).near)
    check(input("Paris", moved = true, browsing = true, fix = false).near)
    check(input("Paris", fix = false) != input("Paris", fix = true))
}
