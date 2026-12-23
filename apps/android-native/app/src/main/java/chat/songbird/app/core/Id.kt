package chat.songbird.app.core

/** A byte id as a map key (ByteArray compares by identity). */
@JvmInline
value class Id(val hex: String) {
    val bytes: ByteArray get() = hex.hexBytes()
    companion object {
        fun of(b: ByteArray) = Id(b.hex())
    }
}

fun ByteArray.hex(): String = toHexString()

fun String.hexBytes(): ByteArray {
    require(length % 2 == 0)
    return ByteArray(length / 2) { i -> substring(i * 2, i * 2 + 2).toInt(16).toByte() }
}
