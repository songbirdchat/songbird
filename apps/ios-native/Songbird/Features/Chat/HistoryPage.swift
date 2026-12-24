/// The store's "before" is exclusive. Include the anchor millisecond and
/// split at its identity so a page boundary inside an album loses no rows.
struct HistoryPage {
    private let refreshing: Bool
    init(refreshing: Bool = false) { self.refreshing = refreshing }

    // An ordinary page needs 60 rows plus up to 80 ties in the live window.
    // The core caps a single page at 500. Never reread all of a long scroll.
    var limit: Int { refreshing ? 500 : 140 }

    func merge<Row>(rows: [Row], anchor: Row, existing: [Row],
                    same: (Row, Row) -> Bool) -> (items: [Row], exhausted: Bool)? {
        guard let at = rows.firstIndex(where: { same($0, anchor) }),
              at > 0 || rows.count < limit else { return nil }
        if !refreshing {
            return (Array(rows[..<at].suffix(60)) + existing, rows.count < limit && at <= 60)
        }
        // Replace the seam from the store, including edits and deletions.
        // Keep deeper history only if the pages still overlap, never across a gap.
        if let first = existing.first, let start = rows[..<at].firstIndex(where: { same($0, first) }) {
            return (Array(rows[start..<at]), start == 0 && rows.count < limit)
        }
        if rows.count == limit {
            let oldest = rows[0]
            if let cut = existing.firstIndex(where: { same($0, oldest) }) {
                return (Array(existing[..<cut]) + rows[..<at], false)
            }
        }
        return (Array(rows[..<at]), rows.count < limit)
    }
}
