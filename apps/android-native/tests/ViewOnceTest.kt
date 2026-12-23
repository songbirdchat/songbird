package chat.songbird.app.chat

import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.runBlocking

// Compile with ViewOnce.kt and kotlinx-coroutines-core, then run ViewOnceTestKt.
fun main() = runBlocking {
    check(viewOnceLabel(mine = true, opened = true, photo = true) == "Sent")
    check(viewOnceLabel(mine = false, opened = true, photo = false) == "Opened")
    check(viewOnceLabel(mine = false, opened = false, photo = false) == "View once video")
    var claims = 0
    var shows = 0
    var active = true
    suspend fun open(claim: suspend () -> Boolean) {
        revealOnce(
            active = { active },
            claim = { claims++; claim() },
            reveal = { shows++ },
        )
    }

    open { false }
    check(claims == 1 && shows == 0)
    open { active = false; true }
    check(claims == 2 && shows == 0)
    open { true }
    check(claims == 2 && shows == 0)
    active = true
    val cancelled = runCatching { open { throw CancellationException() } }
    check(cancelled.exceptionOrNull() is CancellationException && shows == 0)
    open { true }
    check(claims == 4 && shows == 1)
}
