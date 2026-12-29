package chat.songbird.app.core

/**
 * The message field and the saved draft. A draft can arrive after the field is on screen (the
 * core writes one when asking to be added again), so the field takes it until the person types.
 * A field nobody typed in is never saved: that would erase the draft it didn't show.
 */
class DraftField(
    /** The words the draft put in the field. */
    private var given: String,
) {
    /** Someone wrote in the field: from then on it is theirs. */
    var touched = false
        private set

    /** The words to show for the draft there is now, or null to leave the field alone. */
    fun arrives(draft: String): String? {
        if (touched || draft == given) return null
        given = draft
        return draft
    }

    /** The field's words changed, by a person or by a draft put in it. */
    fun changed(text: String) {
        if (text != given) touched = true
    }
}
