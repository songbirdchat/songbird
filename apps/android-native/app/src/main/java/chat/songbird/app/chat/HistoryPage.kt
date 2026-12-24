package chat.songbird.app.chat

/**
 * The store's "before" is exclusive. Include the anchor millisecond and
 * split at its identity so a page boundary inside an album loses no rows.
 */
internal class HistoryPage(private val refreshing: Boolean = false) {
    // An ordinary page needs 60 rows plus up to 80 ties in the live window.
    // The core caps a single page at 500. Never reread all of a long scroll.
    val limit = if (refreshing) 500 else 140

    data class Result<Row>(val items: List<Row>, val exhausted: Boolean)

    fun <Row> merge(rows: List<Row>, anchor: Row, existing: List<Row>, same: (Row, Row) -> Boolean): Result<Row>? {
        val at = rows.indexOfFirst { same(it, anchor) }
        if (at < 0 || (at == 0 && rows.size == limit)) return null
        if (!refreshing) {
            return Result(rows.subList(maxOf(0, at - 60), at) + existing, rows.size < limit && at <= 60)
        }
        // Replace the seam from the store, including edits and deletions.
        // Keep deeper history only if the pages still overlap, never across a gap.
        if (existing.isNotEmpty()) {
            val first = existing.first()
            val start = rows.subList(0, at).indexOfFirst { same(it, first) }
            if (start >= 0) return Result(rows.subList(start, at).toList(), start == 0 && rows.size < limit)
        }
        if (rows.size == limit) {
            val oldest = rows.first()
            val cut = existing.indexOfFirst { same(it, oldest) }
            if (cut >= 0) return Result(existing.subList(0, cut) + rows.subList(0, at), false)
        }
        return Result(rows.take(at), rows.size < limit)
    }
}
