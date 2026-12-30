package chat.songbird.app.core

/** Short names in calls and lists; someone without a name is never just "Songbird". */
fun main() {
    check(firstWord("Ana Pop") == "Ana")
    check(firstWord("🏡 Familia Pop") == "Familia")
    check(firstWord("@ana.p") == "@ana.p")
    check(firstWord("🏡") == "🏡")
    check(firstWord(NO_NAME) == "Songbird user")
}
