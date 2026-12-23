"""Open New group on a disposable Android emulator with two eligible people.
Pass the first two visible display names in order after the serial. Never confirms or creates the group.
"""

import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

PACKAGE = "chat.songbird.app"


def adb(*args):
    return subprocess.check_output(["adb", "-s", sys.argv[1], *args], timeout=30)


def nodes():
    raw = adb("exec-out", "uiautomator", "dump", "/dev/tty")
    xml, sep, _ = raw.partition(b"</hierarchy>")
    if not sep:
        raise AssertionError("Could not read the picker")
    return [n for n in ET.fromstring(xml + sep).iter("node") if n.get("package") == PACKAGE]


def test_two_people():
    before = nodes()
    if not any(n.get("text") == "Pick at least one person to continue." for n in before):
        raise AssertionError("Start with an empty selection on New group")
    targets = []
    for node in before:
        if node.get("text") in sys.argv[2:]:
            x, y, right, bottom = map(int, re.findall(r"\d+", node.get("bounds")))
            targets.append(((x + right) // 2, (y + bottom) // 2))
    if len(targets) != 2:
        raise AssertionError("Two visible candidates with distinct display names required")
    for x, y in targets:
        adb("shell", "input", "tap", str(x), str(y))
        time.sleep(0.65)
    if not any(n.get("text") == "Next: 2 people" for n in nodes()):
        raise AssertionError("Selection moved the second row")
    print("Both original tap targets selected distinct group members")


if __name__ == "__main__":
    if len(sys.argv) != 4 or not re.fullmatch(r"emulator-\d+", sys.argv[1]):
        sys.exit("Specify a disposable Android emulator serial and the first two display names")
    test_two_people()
