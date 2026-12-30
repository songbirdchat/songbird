import Foundation

// swiftc -parse-as-library Songbird/Core/DraftField.swift tests/DraftFieldTest.swift -o /tmp/draft-field-test
@main struct DraftFieldTest {
    static func main() {
        // The draft comes after the field is on screen: it is shown, and closing saves nothing.
        var late = DraftField()
        precondition(late.arrives("") == nil)
        precondition(late.arrives("Please add me again") == "Please add me again")
        late.changed(to: "Please add me again")
        precondition(!late.touched)

        // Once someone types, no draft replaces their words, not even after they clear them.
        late.changed(to: "Please add me again, Ana")
        precondition(late.touched)
        precondition(late.arrives("older words") == nil)
        late.changed(to: "")
        precondition(late.touched && late.arrives("older words") == nil)
    }
}
