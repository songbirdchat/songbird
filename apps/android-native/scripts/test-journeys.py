#!/usr/bin/env python3
"""Run Android instrumentation only on disposable offline SongbirdJourneyA/B emulators.

Build both APKs against the loopback development
backend. Nothing is cleared here. Start with a new AVD and retire it after testing.
"""
import argparse
import json
from pathlib import Path
import re
import secrets
import subprocess
import socket
import socketserver
import sys
import tempfile
import threading
import time
import urllib.parse
from concurrent.futures import ThreadPoolExecutor

ROOT = Path(__file__).resolve().parents[3]
OUT = ROOT / "target/qa/android"
APK = ROOT / "apps/android-native/app/build/outputs/apk"
APP = "chat.songbird.app"
RUNNER = APP + ".test/chat.songbird.qa.LocalJourneys"
WAVES = {
    "fresh": "ART CHAT GIF GROUP LIST MAP MEDIA OBS PLAN POLL STORE STUDIO VIEW",
    "three": "ART AUDIENCE CALL CARE CHAT DATA FIND GIF ID LINK LIST LOCK MAP MEDIA OBS PLAN POLL PUSH REC REG ROUTE SIGNAL SPACE STORE STUDIO TEMP THEME VAULT VIEW",
    "reconnect": "ART AUDIENCE CALL CARE DATA FIND GIF GROUP ID LINK LIST LOCK MAP MEDIA OBS PLAN POLL REC REG SPACE STORE STUDIO TEMP THEME VAULT VIEW",
    "blocked": "ART CALL CARE CHAT DATA GIF GROUP ID LINK LIST LOCK MAP MEDIA OBS PLAN POLL REC REG ROUTE SIGNAL SPACE STORE STUDIO TEMP THEME VAULT",
    "request": "ART AUDIENCE CALL CARE CHAT DATA GIF GROUP ID LINK LOCK MAP MEDIA OBS PLAN POLL PUSH REC REG ROUTE SIGNAL SPACE STORE STUDIO TEMP THEME VAULT VIEW",
    "interrupted": "ART AUDIENCE CALL CARE CHAT DATA FIND GIF GROUP ID LINK LIST LOCK MAP MEDIA OBS PLAN POLL PUSH REC REG ROUTE SIGNAL SPACE STORE STUDIO TEMP THEME VAULT VIEW",
    "denied": "ART AUDIENCE CALL CHAT DATA GIF GROUP ID LIST LOCK OBS PLAN POLL REC REG ROUTE SIGNAL SPACE STORE TEMP THEME VIEW",
    "relaunch": "ART CALL CARE FIND GIF GROUP MAP OBS PLAN POLL REG SPACE STORE VAULT",
    "upgrade": "ART AUDIENCE CALL CARE FIND GIF GROUP MAP MEDIA OBS PLAN POLL REC REG SPACE STORE STUDIO VAULT",
    "local": "ART LIST MAP OBS PLAN POLL REG SPACE STORE",
    "removed": "ART AUDIENCE CALL CARE CHAT DATA FIND GIF ID LINK LIST LOCK MAP MEDIA OBS PLAN POLL PUSH REC REG ROUTE SIGNAL SPACE STORE STUDIO TEMP THEME VAULT VIEW",
    "upthree": "ART AUDIENCE CALL CARE CHAT DATA FIND GIF ID LINK LIST LOCK MAP MEDIA OBS PLAN POLL PUSH REC REG ROUTE SIGNAL SPACE STORE STUDIO TEMP THEME VAULT VIEW",
    "ios": "CALL CARE DATA ID LINK LOCK OBS PLAN REC REG ROUTE STORE STUDIO VAULT",
    "android": "CALL CARE DATA ID LINK LOCK OBS PLAN REC REG ROUTE STORE VAULT",
}

STAGES = """install rejoin interrupted-filter harbor-four connect-picker call-race before-removal read-only preview-check contrast quota quota-recheck quote deferred keyboard-return wake repair-scene harbor removed channel community seed initial tablet-rail filters proxy live defaults relaunch reinstall studio denied layout lock-pair seed-lock keypad seed-ring ring-author ring-legacy
            ring-board ring-open ring-replay ring-owner ring-share ring-media ring-repair ring-studio ring-after ring-hidden ring-short ring-picture ring-answer batch seed-read receipt-history receipt-home receipt-bottom receipt-jump receipt-covered receipt-reconnect
            request accept conversation outgoing paired block blocked inspect more frames pending pending-recheck reconnect""".split() + ["wave-" + mode for mode in WAVES]


class DelayedDelivery(socketserver.BaseRequestHandler):
    """Relay opaque loopback development traffic with a fixed delay in each direction."""
    def handle(self):
        def pump(source, sink):
            try:
                while data := source.recv(65536):
                    time.sleep(0.25)
                    sink.sendall(data)
                    self.server.transferred.set()
            except OSError:
                pass
            finally:
                try:
                    sink.shutdown(socket.SHUT_WR)
                except OSError:
                    pass

        with socket.create_connection(("127.0.0.1", self.server.port), timeout=30) as remote:
            sender = threading.Thread(target=pump, args=(self.request, remote), daemon=True)
            sender.start()
            pump(remote, self.request)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", help="e.g. emulator-5592")
    parser.add_argument("stages", nargs="+", choices=STAGES)
    parser.add_argument("--fresh-c", action="store_true", help="Run the fresh test again on a new profile C")
    parser.add_argument("--removal-group", choices=["Jetty", "Ferry", "Pier"], default="Jetty")
    parser.add_argument("--matrix", action="store_true", help="Use the Android scenario matrix")
    parser.add_argument("--peer", choices=["qapixel", "qapixelb", "qaapple", "qaappleb", "qaapplelock", "qaapplebackup"])
    parser.add_argument("--lock-user", action="store_true", help="Use the isolated qakeypad account on A")
    parser.add_argument("--ring-user", action="store_true", help="Use the isolated Story pair")
    parser.add_argument("--read-user", action="store_true", help="Use the isolated read receipt pair")
    parser.add_argument("--sender", help="Run the same receipt scenario on this second AVD when B is ready")
    opts = parser.parse_args()
    if any(stage.startswith("wave-") for stage in opts.stages):
        require(opts.matrix, "Use --matrix for the matrix.")
    if opts.fresh_c:
        require(opts.matrix and opts.stages in (["wave-fresh"], ["preview-check"]), "Use fresh C only for enrollment and preview.")
    out = ROOT / "target/qa/android-matrix" if opts.matrix else OUT
    require(sum([opts.ring_user, opts.lock_user, opts.read_user]) <= 1, "Choose a single account fixture.")
    require(re.fullmatch(r"emulator-\d{4,5}", opts.serial), "Use a dedicated emulator.")

    def adb(*args, data=None, timeout=180):
        result = subprocess.run(["adb", "-s", opts.serial, *args], input=data, capture_output=True, timeout=timeout)
        require(result.returncode == 0, "ADB operation failed: " + args[0])
        return result.stdout

    def shell(*args, data=None):
        return adb("shell", *args, data=data).decode("utf-8", "replace").strip()

    avd = adb("emu", "avd", "name").decode().splitlines()[0]
    require(avd in ("SongbirdJourneyA", "SongbirdJourneyB"), "Refusing an unrelated device.")
    unit = avd[-1].lower()
    require(not opts.lock_user or unit == "a", "Use the lock fixture on emulator A only.")
    require(shell("getprop", "ro.kernel.qemu") == "1", "Only Android emulators are supported.")
    require(shell("settings", "get", "global", "airplane_mode_on") == "1", "Put the emulator in airplane mode.")
    require(shell("settings", "get", "global", "wifi_on") != "1", "Disable emulator Wi-Fi first.")
    endpoint = json.loads((ROOT / "target/dev-tls/endpoint.json").read_text())
    for name in ("api", "ws_addr", "content_relay", "billing"):
        url = endpoint.get(name)
        if not url:
            continue
        parts = urllib.parse.urlparse(url if "://" in url else "//" + url)
        require(parts.hostname == "127.0.0.1" and parts.port, "Development endpoints must use loopback.")
        address = "tcp:" + str(parts.port)
        adb("reverse", address, address)

    out.mkdir(parents=True, exist_ok=True, mode=0o700)
    failures = 0

    def put(name, data):
        require(name in ("invite", "passcode", "live", "story-audio"), "Unknown fixture type.")
        shell("run-as", APP, "sh", "-c", "'umask 077; cat > cache/qa-" + name + "'", data=data)

    def invoke(stage):
        nonlocal failures
        fixture = "read-" + unit if opts.read_user else "ring-" + unit if opts.ring_user else "lock" if opts.lock_user else unit
        if opts.fresh_c:
            fixture = "fresh-c"
        args = ["-e", "unit", fixture, "-e", "stage", stage]
        if opts.matrix:
            args += ["-e", "group", "Harbor\\ " + opts.removal_group]
        if stage.startswith("wave-"):
            args += ["-e", "cases", WAVES[stage[5:]].replace(" ", ",")]
        if opts.peer:
            args += ["-e", "peer", opts.peer]
        raw = shell("am", "instrument", "-w", *args, RUNNER)
        # Never save raw instrumentation, accessibility, service or system logs.
        safe = [line.removeprefix("JOURNEY ").strip() for line in raw.splitlines() if line.startswith("JOURNEY ")]
        for line in safe:
            print(unit, stage, line, flush=True)
            match = re.fullmatch("SHOT ([a-z-]+)", line)
            if match:
                name = match[1]
                path = "cache/qa-" + name + ".png"
                image = adb("exec-out", "run-as", APP, "cat", path)
                require(image.startswith(b"\x89PNG"), "Invalid capture.")
                (out / f"{unit}-{stage}-{name}.png").write_bytes(image)
                shell("run-as", APP, "rm", "-f", path)
        require(safe and safe[-1].startswith("DONE "), "Instrumentation did not finish. Check the build and fixture.")
        with (out / "checks.txt").open("a") as log:
            log.writelines(f"{unit} {stage} {line}\n" for line in safe)
        failures += int(safe[-1].split()[1])

    def keypad_layouts():
        # This emulator is disposable. Restore its original override settings even if a probe fails.
        def override(name):
            match = re.search(r"Override " + name + r": ([0-9x]+)", shell("wm", name))
            return match.group(1) if match else "reset"

        size, density = override("size"), override("density")
        font = shell("settings", "get", "system", "font_scale")
        rotation = shell("wm", "user-rotation").split()
        require(rotation == ["free"] or rotation == ["lock", "0"], "Use a fresh portrait emulator for lock checks.")
        try:
            shell("wm", "user-rotation", "lock", "0")
            for label, dimensions, dpi, scale in (
                ("compact", "640x1060", "320", "2.0"),
                ("wide", "2400x1080", "420", "1.55"),
                ("portrait", "1080x2400", "420", "1.0"),
            ):
                shell("wm", "size", dimensions)
                shell("wm", "density", dpi)
                shell("settings", "put", "system", "font_scale", scale)
                time.sleep(1)
                invoke("keypad")
                picture = out / f"{unit}-keypad-empty-pad.png"
                if picture.exists():
                    picture.replace(out / f"{unit}-keypad-{label}.png")
        finally:
            shell("wm", "size", size)
            shell("wm", "density", density)
            if font == "null":
                shell("settings", "delete", "system", "font_scale")
            else:
                shell("settings", "put", "system", "font_scale", font)
            shell("wm", "user-rotation", *rotation)

    for stage in opts.stages:
        if stage in ("install", "reinstall"):
            for path in ("debug/app-debug.apk", "androidTest/debug/app-debug-androidTest.apk"):
                require(b"Success" in adb("install", "-r", "-t", str(APK / path)), "APK installation failed.")
            if stage == "install":
                continue
        if stage == "seed-read":
            require(opts.read_user, "Use --read-user for the read receipt pair.")
            put("invite", (out / ("read-" + unit)).read_bytes().strip())
        if stage in ("seed", "seed-lock", "seed-ring", "wave-fresh"):
            put("invite", (out / ("invite-c" if opts.fresh_c else "invite-" + unit)).read_bytes().strip())
        if stage in ("ring-share", "ring-repair") or (stage == "ring-short" and unit == "a"):
            # A generated, silent AAC file. Never read or record microphone audio.
            with tempfile.TemporaryDirectory(dir=out) as folder:
                clip = Path(folder) / "silent.m4a"
                subprocess.run([
                    "ffmpeg", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=44100:cl=mono",
                    "-t", "0.025" if stage == "ring-short" else "5", "-c:a", "aac", "-movflags", "+faststart", str(clip),
                ], capture_output=True, check=True, timeout=30)
                put("story-audio", clip.read_bytes())
        if stage == "live":
            put("live", (ROOT / "apps/desktop/src/chat/fixtures/live-20s.mp4").read_bytes())
        if stage == "wave-request":
            port = urllib.parse.urlparse("//" + endpoint["ws_addr"]).port
            shell("am", "force-stop", APP)
            with socketserver.ThreadingTCPServer(("127.0.0.1", 0), DelayedDelivery) as delayed:
                delayed.port = port
                delayed.daemon_threads = True
                delayed.transferred = threading.Event()
                threading.Thread(target=delayed.serve_forever, daemon=True).start()
                adb("reverse", f"tcp:{port}", f"tcp:{delayed.server_address[1]}")
                try:
                    invoke(stage)
                    require(delayed.transferred.is_set(), "The delayed bridge saw no traffic.")
                finally:
                    adb("reverse", f"tcp:{port}", f"tcp:{port}")
                    delayed.shutdown()
            continue
        if stage in ("denied", "wave-denied"):
            for permission in ("CAMERA", "POST_NOTIFICATIONS", "RECORD_AUDIO", "ACCESS_FINE_LOCATION", "ACCESS_COARSE_LOCATION"):
                name = "android.permission." + permission
                shell("pm", "revoke", APP, name)
                shell("pm", "set-permission-flags", APP, name, "user-set", "user-fixed")
        if stage == "layout":
            before = shell("settings", "get", "system", "font_scale")
            try:
                shell("settings", "put", "system", "font_scale", "1.55")
                invoke(stage)
            finally:
                if before == "null":
                    shell("settings", "delete", "system", "font_scale")
                else:
                    shell("settings", "put", "system", "font_scale", before)
            continue
        if stage.startswith("receipt-"):
            require(opts.read_user and (unit == "a") == (opts.sender is None),
                    "Run on the read pair B with --sender pointing to A.")
            if unit == "a":
                invoke(stage)
                continue
            port = "tcp:" + str(urllib.parse.urlparse("//" + endpoint["ws_addr"]).port)
            path = "cache/qa-read-ready"
            shell("run-as", APP, "rm", "-f", path)
            reconnect = stage == "receipt-reconnect"
            if reconnect:
                shell("am", "force-stop", APP)
                adb("reverse", "--remove", port)
            with ThreadPoolExecutor(max_workers=1) as pool:
                task = pool.submit(invoke, stage)
                try:
                    deadline = time.monotonic() + 40
                    while not task.done() and time.monotonic() < deadline:
                        if "qa-read-ready" in shell("run-as", APP, "ls", "cache").splitlines():
                            break
                        time.sleep(0.35)
                    if not task.done():
                        sender = subprocess.Popen([sys.executable, __file__, opts.sender, stage, "--read-user"])
                        if reconnect:
                            time.sleep(5)
                            adb("reverse", port, port)
                            shell("run-as", APP, "rm", "-f", path)
                        failures += int(sender.wait(timeout=90) != 0)
                finally:
                    if reconnect:
                        adb("reverse", port, port)
                    shell("run-as", APP, "rm", "-f", path)
                task.result()
            continue
        if stage in ("reconnect", "interrupted-filter", "wave-blocked", "wave-reconnect", "wave-interrupted"):
            # Remove only the local delivery bridge. The local API stays up for account lookup.
            port = "tcp:" + str(urllib.parse.urlparse("//" + endpoint["ws_addr"]).port)
            path = "cache/qa-resume"
            shell("run-as", APP, "rm", "-f", path)
            shell("am", "force-stop", APP)
            adb("reverse", "--remove", port)
            with ThreadPoolExecutor(max_workers=1) as pool:
                task = pool.submit(invoke, stage)
                try:
                    deadline = time.monotonic() + 55
                    while not task.done() and time.monotonic() < deadline:
                        if shell("run-as", APP, "ls", "cache").splitlines().count("qa-resume"):
                            if stage == "wave-interrupted":
                                ready = out / (opts.removal_group.lower() + "-ready")
                                done = out / (opts.removal_group.lower() + "-done")
                                require(not done.exists(), "Use a fresh removal pair.")
                                ready.touch()
                                deadline = time.monotonic() + 95
                                while not done.exists() and time.monotonic() < deadline:
                                    time.sleep(0.5)
                                require(done.exists(), "No confirmed group removal.")
                            break
                        time.sleep(0.6)
                finally:
                    adb("reverse", port, port)
                    shell("run-as", APP, "rm", "-f", path)
                task.result()
            continue
        if stage == "lock-pair":
            # The code is used for these two instrumentation launches only.
            digits = str(100000 + secrets.randbelow(900000)).encode("ascii")
            for step in ("lock", "unlock"):
                try:
                    put("passcode", digits)
                    invoke(step)
                finally:
                    shell("run-as", APP, "rm", "-f", "cache/qa-passcode")
                if step == "lock" and opts.lock_user:
                    keypad_layouts()
            continue
        invoke(stage)
    return 1 if failures else 0


def require(ok, message):
    if not ok:
        raise SystemExit(message)


if __name__ == "__main__":
    sys.exit(main())
