import Foundation

// swiftc -parse-as-library Songbird/Core/Names.swift tests/NamesTest.swift -o /tmp/names-test
@main struct NamesTest {
    static func main() {
        precondition(Names.first("Ana Pop") == "Ana")
        precondition(Names.first("🏡 Familia Pop") == "Familia")
        precondition(Names.first("@ana.p") == "@ana.p")
        precondition(Names.first("🏡") == "🏡")
        precondition(Names.first(Names.unknown) == "Songbird user")
    }
}
