package chat.songbird.app.plans

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.withTimeoutOrNull

/** A successful empty answer is different from failing to reach the store. */
internal suspend fun <T : Any> playQuery(
    timeoutMs: Long = 10_000,
    start: ((T?, String?) -> Unit) -> Unit,
): T {
    val reply = CompletableDeferred<T>()
    try {
        start { value, error ->
            when {
                error != null -> reply.completeExceptionally(StoreProblem(error))
                value != null -> reply.complete(value)
                else -> reply.completeExceptionally(StoreProblem(NO_REPLY))
            }
        }
        return withTimeoutOrNull(timeoutMs) { reply.await() } ?: throw StoreProblem(NO_REPLY)
    } finally {
        // A late or repeated Play callback cannot resume a cancelled screen.
        reply.cancel()
    }
}

private const val NO_REPLY = "Google Play didn't answer. Check your connection and try again."

/** A plan is sold at its base price. Never silently substitute a trial or introductory offer. */
internal fun <T> baseOffer(offers: List<T>?, offerId: (T) -> String?): T? =
    offers?.firstOrNull { offerId(it) == null }

/** Why the store can't sell, in the words a screen shows. */
class StoreProblem(message: String) : Exception(message) {
    companion object {
        const val UNAVAILABLE = "Google Play doesn't sell this plan here."
    }
}
