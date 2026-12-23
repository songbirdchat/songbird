package chat.songbird.app.media

import java.io.InputStream

/** Server object limit (PROTOCOL §7). Picker size metadata may be missing or incorrect. */
internal const val MAX_FILE_BYTES = 100L * 1024 * 1024

/** Read one extra byte so we can reject oversize content without sending a truncated file. */
internal fun InputStream.readAttachment(limit: Int = MAX_FILE_BYTES.toInt()): ByteArray? =
    readNBytes(limit + 1).takeIf { it.size <= limit }
