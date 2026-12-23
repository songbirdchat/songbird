"""Regression test for navigation after a successful registration.

Use a disposable emulator on a local development backend. Start at the "Set up
your profile" step with a newly registered test account. The test saves a test
name, checks Back at recovery and force-stops the app. It never saves the UI
tree, logs field values or exports the recovery key.
"""

import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

PACKAGE = "chat.songbird.app"


def adb(*args):
    return subprocess.check_output(["adb", "-s", sys.argv[1], *args], timeout=30)


def find(label, wait=15):
    until = time.monotonic() + wait
    while time.monotonic() < until:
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


def test_registration():
    find("Set up your profile")
    tap("Your name")
    adb("shell", "input", "text", "QA")
    tap("Continue")
    find("Save your recovery key")
    adb("shell", "input", "keyevent", "BACK")
    find("Save your recovery key")
    print("Back at recovery did not reopen registration")
    adb("shell", "am", "force-stop", PACKAGE)
    adb("shell", "am", "start", "-W", "-n", PACKAGE + "/.MainActivity")
    find("Save your recovery key", wait=30)
    print("Interrupted setup resumed at recovery")


if __name__ == "__main__":
    if len(sys.argv) != 2 or not re.fullmatch(r"emulator-\d+", sys.argv[1]):
        sys.exit("Specify a disposable Android emulator serial")
    test_registration()
