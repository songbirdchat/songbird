package chat.songbird.app.core

/** The pure rules onboarding follows (the NSH app's `store/ext_onboarding.rs`, ON-2..ON-6). */
object OnboardingRules {
    /** An invite code's symbols: 24 Crockford base32 (proto `registration::invite::parse`). */
    const val INVITE_LENGTH = 24

    /**
     * One typed character as a Crockford symbol: case-insensitive, I and L read as 1, O as 0,
     * U not in the alphabet; separators drop.
     */
    private fun crockford(c: Char): Char? = when (val u = c.uppercaseChar()) {
        'I', 'L' -> '1'
        'O' -> '0'
        'U' -> null
        else -> if (u in 'A'..'Z' || u in '0'..'9') u else null
    }

    /** The code as typed or pasted, cleaned: symbols only, upper case, at most 24. */
    fun normalizeInvite(raw: String): String = raw.mapNotNull(::crockford).take(INVITE_LENGTH).joinToString("")

    /** The code in its groups of four (`K7P2-QX9M-…`). */
    fun formatInvite(raw: String): String = groups(normalizeInvite(raw), 4).joinToString("-")

    fun inviteComplete(raw: String): Boolean = normalizeInvite(raw).length == INVITE_LENGTH

    /** The invite inside a pasted link (`https://songbird.chat/i#CODE`) or the code itself. */
    fun inviteFrom(text: String): String = text.substringAfter('#', text)

    fun groups(s: String, n: Int): List<String> = s.chunked(n)

    // Recovery key

    /** The key's symbols, without separators, upper case. */
    fun keySymbols(key: String): String = key.filter { it.isLetterOrDigit() }.uppercase()

    /** Whether `typed` is the last four symbols of `key`. */
    fun keyTailMatches(key: String, typed: String): Boolean {
        val t = keySymbols(typed)
        return t.length == 4 && t == keySymbols(key).takeLast(4)
    }

    /** 64 symbols: a key that could be one. */
    fun keyWellFormed(typed: String): Boolean = keySymbols(typed).length == 64

    /** The key as typed, in dashed groups of four. */
    fun formatKeyInput(typed: String): String = groups(keySymbols(typed).take(64), 4).joinToString("-")

    // Usernames

    /** Up to three other names when the chosen one was taken (ON-4). */
    fun suggestions(name: String, problem: (String) -> String?): List<String> {
        val stem = name.trim().trim('@').lowercase()
        if (stem.isEmpty()) return emptyList()
        val n = stem.length
        val all = listOf("$stem.chat", "${stem}_${7 + n % 3}", "the.$stem", "$stem${20 + n}", "$stem.eu")
        return all.filter { problem(it) == null }.take(3)
    }
}
