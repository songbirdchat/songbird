"""Run with python3 test-story-audience.py emulator-XXXX on a disposable Pixel.
Start on Chats with Stories enabled and one eligible direct chat in a Team list.
Only exercises a new draft. Does not send or modify the list.
"""
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

PACKAGE = "chat.songbird.app"


def adb(*args):
    return subprocess.check_output(["adb", "-s", sys.argv[1], *args], timeout=20)


def find(label):
    for _ in range(3):
        time.sleep(0.5)
        dump = adb("exec-out", "uiautomator", "dump", "/dev/tty")
        xml, sep, _ = dump.partition(b"</hierarchy>")
        if sep:
            for node in ET.fromstring(xml + sep).iter("node"):
                if node.get("package") != PACKAGE:
                    continue
                if label in (node.get("text"), node.get("content-desc")):
                    return node
    raise AssertionError(f"Missing control: {label}")


def tap(label):
    node = find(label)
    x, y, right, bottom = map(int, re.findall(r"\d+", node.get("bounds")))
    adb("shell", "input", "tap", str((x + right) // 2), str((y + bottom) // 2))


def type_text(text):
    time.sleep(0.8)
    adb("shell", "input", "text", text)
    adb("shell", "input", "keyevent", "BACK")


def switch_apps():
    adb("shell", "input", "keyevent", "HOME")
    time.sleep(12)
    adb("shell", "am", "start", "-n", PACKAGE + "/.MainActivity")


def test_owner():
    # Use a live post on the posting device. Never confirm deletion.
    tap("Your story")
    tap("Pause")
    tap("Activity")
    find("Story activity")
    tap("Done")
    tap("Delete")
    find("Delete this story?")
    tap("Cancel")
    tap("Add more")
    find("New story")
    tap("Close")
    find("Your story")
    print("Viewer list, cancel deletion and Add more passed")


def test_audience():
    tap("Add story")
    tap("Add text")
    type_text("Sunset")
    tap("Place")
    tap("Highlight")
    tap("Audience →")
    tap("Team")
    find("Audience · 1")
    tap("Search people")
    type_text("keepquery")
    switch_apps()
    find("keepquery")
    find("Audience · 1")
    tap("Done")
    tap("1 selected")
    tap("Clear")
    tap("Back")
    find("Sunset")
    tap("1 selected")
    tap("Review · 1")
    switch_apps()
    find("Share with 1")
    tap("Back")
    tap("Back")
    tap("Preview")
    tap("Done")
    tap("Close")
    tap("Keep editing")
    find("Sunset")
    find("1 selected")
    tap("Close")
    tap("Discard")
    find("Add story")
    print("Story audience and draft survived both app switches")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3) or not re.fullmatch(r"emulator-\d+", sys.argv[1]):
        sys.exit("Specify a disposable Android emulator serial and optionally --owner")
    if len(sys.argv) == 2:
        test_audience()
    elif sys.argv[2] == "--owner":
        test_owner()
    else:
        sys.exit("Unknown option")
