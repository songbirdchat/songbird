"""Pictures and films of the built site, for review by eye. `python3 tests/pictures.py OUT [film|WxH…]`.
Pictures: the run is stopped at a virtual time, so two builds draw the same moment. Nothing is
approved by itself: a person looks at them. Films are recorded as the page plays."""
import os, subprocess, sys
from pathlib import Path
from playwright.sync_api import sync_playwright

HERE = Path(__file__).parent
AT = "http://127.0.0.1:5299"
SIZES = [(320, 640), (390, 844), (430, 932), (844, 390), (768, 1024), (1024, 768), (1280, 720), (1440, 900), (1920, 1080)]
STOP = "async (t) => { theatre.run.pause(); await theatre.run.runTo(t); }"
# name, address, virtual ms, what is done then
STATES = [
    ("home", "/", 3_000, ""),
    ("board", "/sim/", 0, ""),
    ("no-signal", "/sim/#platform-change", 6_500, "theatre.select('lia.phone')"),
    ("all-devices", "/sim/#platform-change", 6_500, "document.querySelector('.pp-all').click()"),
    ("group-call", "/sim/#group-video", 9_000, "theatre.select('mara.phone')"),
    ("services-view", "/sim/#group-video", 9_000, "theatre.tab('privacy')"),
    ("trace", "/sim/#lost-ack-one-copy", 9_000, "theatre.tab('trace')"),
    ("bad-link", "/sim/#r1.AAAA", None, ""),
]
PAGES = ["/", "/how-it-works/", "/privacy/", "/reliability/", "/get/", "/help/", "/security/", "/nothing-here"]
TWICE = {(390, 844), (1440, 900)}


def settle(p, t, do):
    if t is not None:
        p.evaluate("document.querySelector('.home-rest') && document.querySelector('#live').scrollIntoView()")
        for _ in range(400):
            if p.evaluate("!!window.theatre?.state.s && theatre.run.events.length > 0"):
                break
            p.wait_for_timeout(50)
        if t:
            p.evaluate(STOP, t)
        if do:
            p.evaluate(do)
    p.wait_for_timeout(900)


def pictures(b, out, sizes):
    looks = [("", {}), ("-dark", {"color_scheme": "dark"}), ("-still", {"reduced_motion": "reduce"}), ("-contrast", {"contrast": "more"})]
    n = 0
    for w, h in sizes:
        for look, more in looks if (w, h) in TWICE else looks[:1]:
            c = b.new_context(viewport={"width": w, "height": h}, device_scale_factor=2 if (w, h) == (390, 844) else 1, has_touch=w < 1000, **more)
            for name, at, t, do in STATES:
                p = c.new_page()
                p.goto(AT + at)
                settle(p, t, do)
                p.screenshot(path=out / f"{name}-{w}x{h}{look}.png")
                p.close()
                n += 1
            if (w, h) in TWICE and not look:
                for path in PAGES:
                    p = c.new_page()
                    p.goto(AT + path)
                    p.wait_for_timeout(200)
                    p.screenshot(path=out / f"page{path.rstrip("/").replace("/", "-") or "-home"}-{w}x{h}.png", full_page=True)
                    p.close()
                    n += 1
            c.close()
    print(f"{n} pictures in {out}")


def film(b, out, w, h):
    """The acceptance walk: no signal, a message, a lost answer, back, what the service saw, a call."""
    c = b.new_context(viewport={"width": w, "height": h}, record_video_dir=out, record_video_size={"width": w, "height": h}, has_touch=w < 800)
    p = c.new_page()
    p.goto(AT + "/")
    settle(p, 0, "")
    step = lambda text, wait: (p.locator(".th-steps").get_by_role("button", name=text).first.click(timeout=45_000), p.wait_for_timeout(wait))
    p.wait_for_timeout(1500)
    step("Take Lia offline", 2500)
    step("Also lose Mara’s confirmation", 1500)
    step("Send “They moved us to platform 4.”", 5000)
    p.get_by_role("link", name="Open simulator").click()
    p.wait_for_timeout(2500)
    step("Bring Lia back", 5000)
    step("Let Lia open the chat", 2500)
    step("Reply “I see you!”", 3500)
    step("See what the service saw", 4000)
    for _ in range(3):  # on a phone the sheet is over the people
        if not p.locator(".pp-all").is_visible():
            p.locator(".sheet-grip").click()
            p.wait_for_timeout(500)
    p.locator(".pp-all").click()
    p.wait_for_timeout(2500)
    p.evaluate("theatre.play('group-video')")
    p.wait_for_timeout(15_000)
    p.evaluate("theatre.play('switch-here')")
    p.wait_for_timeout(14_000)
    path = Path(p.video.path())
    c.close()
    path.rename(out / f"walk-{w}x{h}.webm")
    print(out / f"walk-{w}x{h}.webm")


def main():
    out = Path(sys.argv[1]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    server = subprocess.Popen(["node", str(HERE / "serve.mjs"), "5299"], stdout=subprocess.PIPE)
    server.stdout.readline()
    try:
        with sync_playwright() as p:
            b = p.chromium.launch(executable_path=os.environ.get("CHROME"), args=["--no-sandbox"] if os.geteuid() == 0 else [])
            if "film" in sys.argv:
                for w, h in [(1280, 720), (390, 844)]:
                    film(b, out, w, h)
            else:
                asked = [tuple(map(int, a.split("x"))) for a in sys.argv[2:]]
                pictures(b, out, asked or SIZES)
            b.close()
    finally:
        server.terminate()


main()
