package chat.songbird.app.chat

fun main() {
    check(!canChangeCaption(101uL, 100uL, false))
    check(canChangeCaption(100uL, 100uL, false))
    check(canChangeCaption(100uL, 900099uL, false))
    check(!canChangeCaption(100uL, 900100uL, false))
    check(!canChangeCaption(100uL, 100uL, true))
    check(canChangeCaption(ULong.MAX_VALUE, ULong.MAX_VALUE, false))
    check(captionFits("🕊".repeat(1024)))
    check(!captionFits("🕊".repeat(1024) + "x"))
    check(captionFits(""))
}
