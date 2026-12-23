package chat.songbird.app.media

import java.io.ByteArrayInputStream
import java.io.InputStream

fun main() {
    val exact = ByteArray(32) { it.toByte() }
    check(ByteArrayInputStream(exact).readAttachment(32)?.contentEquals(exact) == true)
    check(ByteArrayInputStream(ByteArray(33)).readAttachment(32) == null)
    val unlimited = object : InputStream() {
        var count = 0

        override fun read(): Int {
            check(++count <= 33)
            return 65
        }
    }
    check(unlimited.readAttachment(32) == null && unlimited.count == 33)
}
