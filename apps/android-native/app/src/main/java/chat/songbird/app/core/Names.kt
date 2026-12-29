package chat.songbird.app.core

/** The core's stand-in for someone with no name on this device (`profile::NO_NAME`). */
const val NO_NAME = "Songbird user"

/**
 * The first word of a name, skipping a lone emoji ("Familia 🏡" → "Familia"). The stand-in stays
 * whole, or everyone without a name would be "Songbird".
 */
fun firstWord(name: String): String =
    if (name == NO_NAME) name else name.split(' ').firstOrNull { w -> w.any { it.isLetterOrDigit() } } ?: name
