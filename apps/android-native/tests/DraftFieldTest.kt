package chat.songbird.app.core

/** A draft that arrives late is shown until someone types, and an untouched field is never saved. */
fun main() {
    val late = DraftField("")
    check(late.arrives("") == null)
    check(late.arrives("Please add me again") == "Please add me again")
    late.changed("Please add me again")
    check(!late.touched)

    late.changed("Please add me again, Ana")
    check(late.touched)
    check(late.arrives("older words") == null)
    late.changed("")
    check(late.touched && late.arrives("older words") == null)
}
