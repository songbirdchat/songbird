import chat.songbird.app.chat.HistoryPage

private data class Row(val id: Int, val edited: Boolean = false)

fun main() {
    fun same(a: Row, b: Row) = a.id == b.id
    val db = (1..140).map(::Row)
    val first = HistoryPage()
    val older = first.merge(db.takeLast(first.limit), db[60], emptyList(), ::same)!!
    check(older.items == db.take(60))
    for (arrivals in listOf(1, 2, 17, 79, 80, 81, 117, 200, 520)) {
        val next = (1..140 + arrivals).map(::Row).toMutableList()
        next[17] = Row(18, true)
        next.removeAt(24)
        val live = next.takeLast(80)
        val refresh = HistoryPage(refreshing = true)
        val result = refresh.merge(next.takeLast(refresh.limit), live.first(), older.items, ::same)!!
        val combined = result.items + live
        check(combined == next.takeLast(combined.size))
        if (arrivals <= 80) check(combined == next)
    }
    // The live anchor can be anywhere in a run of equal timestamps.
    for (ties in 1..80) {
        for (before in listOf(0, 1, 59, 60, 61, 79, 80, 81, 139, 140, 141, 499, 500, 501)) {
            val sent = (0 until before + 80).map(::Row)
            val anchor = sent[before]
            val rows = sent.take(before + ties).takeLast(first.limit)
            val page = first.merge(rows, anchor, emptyList(), ::same)!!
            check(page.items == sent.take(before).takeLast(60))
            check(!page.exhausted || before <= 60)
            val refresh = HistoryPage(refreshing = true)
            val moved = (0 until before + 81).map(::Row)
            val shifted = moved.take(before + 1 + ties).takeLast(refresh.limit)
            val newPage = refresh.merge(shifted, moved[before + 1], page.items, ::same)!!
            check(newPage.items.last() == anchor)
            check(newPage.items + moved.takeLast(80) == moved.takeLast(newPage.items.size + 80))
        }
    }
    // The inclusive timestamp query returns the whole same-millisecond suffix.
    val overlap = first.merge((21..110).map(::Row), Row(81), (81..140).map(::Row), ::same)!!
    check(overlap.items == (21..140).map(::Row))
    check(overlap.exhausted)
    check(first.merge(emptyList(), db.first(), emptyList(), ::same) == null)
    val deep = (1..700).map(::Row)
    val cap = HistoryPage(refreshing = true)
    check(cap.limit == 500)
    val shifted = cap.merge((282..781).map(::Row), Row(702), deep, ::same)!!
    check(shifted.items == (1..701).map(::Row))
    check(!shifted.exhausted)
    check(first.merge(listOf(Row(1)), Row(1), emptyList(), ::same)!!.exhausted)
}
