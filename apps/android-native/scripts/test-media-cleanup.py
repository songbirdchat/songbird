"""Check startup cleanup on a disposable Android emulator with the debug APK.

Creates empty sentinels only, in the app's cache. Never reads media contents.
"""

import re
import secrets
import subprocess
import sys
import time

PACKAGE = "chat.songbird.app"


def shell(*args):
    return subprocess.check_output(["adb", "-s", sys.argv[1], "shell", *args], timeout=30)


def files(*args):
    return shell("run-as", PACKAGE, *args)


def exists(path):
    try:
        files("test", "-f", path)
    except subprocess.CalledProcessError:
        return False
    return True


def test_cache_sweep():
    shell("am", "force-stop", PACKAGE)
    nonce = str(secrets.randbits(60))
    dirs = ["open", "outgoing", "shared", "scene", "story", "once"]
    files("mkdir", "-p", *["cache/" + d for d in dirs])
    stale = [f"cache/{d}/qa-{nonce}" for d in dirs]
    stale += [f"cache/story-{nonce}.mp4", f"cache/story-{nonce}.m4a"]
    control = f"cache/qa-{nonce}"
    files("touch", control, *stale)
    assert all(exists(name) for name in stale + [control])
    shell("am", "start", "-W", "-n", PACKAGE + "/.MainActivity")
    # New files opened in the same process must survive the background cleanup.
    files("mkdir", "-p", "cache/open")
    fresh = f"cache/open/new-{nonce}"
    files("touch", fresh)

    def not_deleted():
        # A rename protects new files but leaves plaintext on disk until deletion finishes.
        return files("find", "cache", "-type", "f", "-name", f"'*{nonce}*'").decode().splitlines()

    deadline = time.monotonic() + 10
    while time.monotonic() < deadline and set(not_deleted()) != {control, fresh}:
        time.sleep(0.5)
    assert exists(control) and exists(fresh), "Unrelated or new cache data was deleted"
    remaining = set(not_deleted()) - {control, fresh}
    files("rm", "-f", control, fresh, *[name for name in stale if exists(name)])
    assert not remaining, f"Stale files survived a cold launch: {remaining}"
    print("Stale media removed, new and unrelated files retained")


if __name__ == "__main__":
    if len(sys.argv) != 2 or not re.fullmatch(r"emulator-\d+", sys.argv[1]):
        sys.exit("Specify a disposable Android emulator serial")
    test_cache_sweep()
