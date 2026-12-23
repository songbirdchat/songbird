import chat.songbird.app.chat.showJumpToLatest
import kotlin.math.roundToInt

fun main() {
    for (density in listOf(1f, 1.5f, 2f, 2.625f, 3f, 4f)) {
        fun px(dp: Int) = (dp * density).roundToInt()
        val grace = px(24)
        // The bottom spacer is still on screen, even during an unread-count update.
        check(!showJumpToLatest(0, px(7), grace, 1))
        // At 16 dp off the bottom, 8 dp of the final row has been clipped.
        check(!showJumpToLatest(1, px(8), grace, 0))
        check(!showJumpToLatest(1, grace, grace, 0))
        check(showJumpToLatest(1, grace + 1, grace, 0))
        check(showJumpToLatest(1, px(900), grace, 0))
        check(showJumpToLatest(1, px(8), grace, 1))
        check(showJumpToLatest(2, 0, grace, 0))
        check(showJumpToLatest(1000, px(20), grace, 0))
    }
}
