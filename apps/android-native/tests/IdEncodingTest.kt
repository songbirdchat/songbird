package chat.songbird.app.core

import java.util.Locale
import kotlin.random.Random

/** UI keys and persisted paths must remain byte-for-byte identical, including for negative bytes. */
fun main() {
    val random = Random(31)
    val ids = List(512) { random.nextBytes(16) } + listOf(ByteArray(0), ByteArray(256) { it.toByte() })
    for (locale in listOf(Locale.US, Locale.forLanguageTag("ar-EG"), Locale.forLanguageTag("tr-TR"))) {
        Locale.setDefault(locale)
        for (id in ids) {
            val expected = id.joinToString("") { "%02x".format(it) }
            check(id.hex() == expected)
            check(id.hex().hexBytes().contentEquals(id))
        }
    }
    check(byteArrayOf(0, 15, 16, -128, -1).hex() == "000f1080ff")
    check(runCatching { "abc".hexBytes() }.isFailure)
    check(runCatching { "xy".hexBytes() }.isFailure)
}
