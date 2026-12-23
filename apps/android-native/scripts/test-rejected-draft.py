"""Use only on a disposable account already removed from test group PairQA.
Start with that conversation open and an empty composer.
"""
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET


def adb(*args):
    return subprocess.check_output(["adb", "-s", sys.argv[1], *args], timeout=30)


def nodes():
    raw = adb("exec-out", "uiautomator", "dump", "/dev/tty")
    xml, sep, _ = raw.partition(b"</hierarchy>")
    if not sep:
        raise AssertionError("Could not read the conversation")
    return [n for n in ET.fromstring(xml + sep).iter("node") if n.get("package") == "chat.songbird.app"]


def tap(node):
    x, y, right, bottom = map(int, re.findall(r"\d+", node.get("bounds")))
    adb("shell", "input", "tap", str((x + right) // 2), str((y + bottom) // 2))


def composer(items):
    return next(n for n in items if n.get("class") == "android.widget.EditText")


def test_rejection():
    before = nodes()
    assert any("PairQA" in (n.get("text", "") + n.get("content-desc", "")) for n in before)
    field = composer(before)
    assert field.get("text") in ("", "Message")
    tap(field)
    time.sleep(1)
    adb("shell", "input", "text", "KeepDraft")
    time.sleep(2)
    tap(next(n for n in nodes() if n.get("content-desc") == "Send"))
    time.sleep(2)
    assert composer(nodes()).get("text") == "KeepDraft", "Rejected send discarded the draft"
    print("Rejected message remained editable")


if __name__ == "__main__":
    if len(sys.argv) != 2 or not re.fullmatch(r"emulator-\d+", sys.argv[1]):
        sys.exit("Specify a disposable Android emulator serial")
    test_rejection()
