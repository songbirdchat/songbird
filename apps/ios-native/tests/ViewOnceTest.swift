import Foundation

// swiftc -parse-as-library Songbird/Features/Chat/ViewOnceItem.swift tests/ViewOnceTest.swift -o /tmp/view-once-test
@main struct ViewOnceTest {
    enum Failure: Error { case store }

    @MainActor static func main() async throws {
        // The sender stores a viewed marker immediately. It is not a remote receipt.
        precondition(ViewOnceState(mine: true, opened: true) == .sent)
        precondition(ViewOnceState(mine: true, opened: false) == .sent)
        precondition(ViewOnceState(mine: false, opened: true) == .opened)
        precondition(ViewOnceState(mine: false, opened: false) == .available)
        let movie = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try Data([1]).write(to: movie)
        let denied = await ViewOnceItem<Data>.open(.video(movie), active: { true }) {
            throw Failure.store
        }
        precondition(denied == nil && !FileManager.default.fileExists(atPath: movie.path))
        var active = true
        var calls = 0
        let photo = ViewOnceItem<Data>.Media.photo(Data([2]))
        let interrupted = await ViewOnceItem.open(photo, active: { active }) { calls += 1; active = false }
        let inactive = await ViewOnceItem.open(photo, active: { active }) { calls += 1 }
        precondition(interrupted == nil && inactive == nil && calls == 1)
        try Data([3]).write(to: movie)
        var accepted = await ViewOnceItem<Data>.open(.video(movie), active: { true }) { calls += 1 }
        precondition(accepted != nil && calls == 2 && FileManager.default.fileExists(atPath: movie.path))
        accepted = nil
        precondition(!FileManager.default.fileExists(atPath: movie.path))
    }
}
