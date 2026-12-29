import Foundation

/// The message field and the saved draft. A draft can arrive after the field is on screen (the
/// core writes one when asking to be added again), so the field takes it until the person types.
/// A field nobody typed in is never saved: that would erase the draft it didn't show.
struct DraftField {
    /// The words the draft put in the field.
    private(set) var given = ""
    /// Someone wrote in the field: from then on it is theirs.
    private(set) var touched = false

    /// The words to show for the draft there is now, or nil to leave the field alone.
    mutating func arrives(_ draft: String) -> String? {
        guard !touched, draft != given else { return nil }
        given = draft
        return draft
    }

    /// The field's words changed, by a person or by a draft put in it.
    mutating func changed(to text: String) {
        if text != given { touched = true }
    }
}
