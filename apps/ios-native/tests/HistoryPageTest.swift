import Foundation

@main struct HistoryPageTest {
    struct Row: Equatable {
        let id: Int
        var edited = false
        init(_ id: Int) { self.id = id }
    }

    static func main() {
        func same(_ a: Row, _ b: Row) -> Bool { a.id == b.id }
        let db = (1...140).map(Row.init)
        let first = HistoryPage()
        let older = first.merge(rows: Array(db.suffix(first.limit)), anchor: db[60], existing: [], same: same)!
        precondition(older.items == Array(db.prefix(60)))
        for arrivals in [1, 2, 17, 79, 80, 81, 117, 200, 520] {
            var next = (1...(140 + arrivals)).map(Row.init)
            next[17].edited = true
            next.remove(at: 24)
            let live = Array(next.suffix(80))
            let refresh = HistoryPage(refreshing: true)
            let result = refresh.merge(rows: Array(next.suffix(refresh.limit)), anchor: live[0], existing: older.items, same: same)!
            let combined = result.items + live
            precondition(combined == Array(next.suffix(combined.count)))
            if arrivals <= 80 { precondition(combined == next) }
        }
        // The live anchor can be anywhere in a run of equal timestamps.
        for ties in 1...80 {
            for before in [0, 1, 59, 60, 61, 79, 80, 81, 139, 140, 141, 499, 500, 501] {
                let sent = (0..<(before + 80)).map(Row.init)
                let anchor = sent[before]
                let rows = Array(sent.prefix(before + ties).suffix(first.limit))
                let page = first.merge(rows: rows, anchor: anchor, existing: [], same: same)!
                precondition(page.items == Array(sent.prefix(before).suffix(60)))
                precondition(!page.exhausted || before <= 60)
                let refresh = HistoryPage(refreshing: true)
                let moved = (0..<(before + 81)).map(Row.init)
                let shifted = Array(moved.prefix(before + 1 + ties).suffix(refresh.limit))
                let newPage = refresh.merge(rows: shifted, anchor: moved[before + 1], existing: page.items, same: same)!
                precondition(newPage.items.last == anchor)
                precondition(newPage.items + Array(moved.suffix(80)) == Array(moved.suffix(newPage.items.count + 80)))
            }
        }
        // The inclusive timestamp query returns the whole same-millisecond suffix.
        let overlap = first.merge(rows: (21...110).map(Row.init), anchor: Row(81), existing: (81...140).map(Row.init), same: same)!
        precondition(overlap.items == (21...140).map(Row.init))
        precondition(overlap.exhausted)
        precondition(first.merge(rows: [], anchor: db[0], existing: [], same: same) == nil)
        let deep = (1...700).map(Row.init)
        let cap = HistoryPage(refreshing: true)
        precondition(cap.limit == 500)
        let shifted = cap.merge(rows: (282...781).map(Row.init), anchor: Row(702), existing: deep, same: same)!
        precondition(shifted.items == (1...701).map(Row.init))
        precondition(!shifted.exhausted)
        precondition(HistoryPage().merge(rows: [Row(1)], anchor: Row(1), existing: [], same: same)!.exhausted)
    }
}
