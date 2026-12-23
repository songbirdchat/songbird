import chat.songbird.app.plans.StoreProblem
import chat.songbird.app.plans.baseOffer
import chat.songbird.app.plans.playQuery
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking

fun main() = runBlocking {
    check(playQuery<List<String>> { it(emptyList(), null) }.isEmpty())
    check(playQuery<String> { done -> done("active", null); done("later", null) } == "active")
    val error = runCatching { playQuery<List<String>> { it(emptyList(), "offline") } }.exceptionOrNull()
    check(error is StoreProblem && error.message == "offline")
    check(runCatching { playQuery<String> { it(null, null) } }.exceptionOrNull() is StoreProblem)
    lateinit var late: (String?, String?) -> Unit
    check(runCatching { playQuery<String>(5) { late = it } }.exceptionOrNull() is StoreProblem)
    late("late", null)
    val screen = launch(start = CoroutineStart.UNDISPATCHED) {
        playQuery<String> { late = it }
        error("closed screen received result")
    }
    screen.cancelAndJoin()
    late("late", null)
    check(screen.isCancelled)
    data class Offer(val id: String?)
    val trial = Offer("trial")
    val base = Offer(null)
    check(baseOffer(listOf(trial, base)) { it.id } === base)
    check(baseOffer(listOf(trial)) { it.id } == null)
    check(baseOffer<Offer>(null) { it.id } == null)
}
