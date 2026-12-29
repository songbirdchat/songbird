"""The built site in Firefox and in WebKitGTK, the engine of Safari on Linux, through WebDriver.
`npm run build` first; needs Python's selenium, and FIREFOX (with GECKODRIVER) or MINIBROWSER to name
the programs. What isn't named is said to be skipped. `python3 tests/engines.py [firefox|webkit] [name…]`"""
import json, os, re, shutil, subprocess, sys, time
from pathlib import Path
from selenium import webdriver
from selenium.common.exceptions import StaleElementReferenceException, ElementNotInteractableException
from selenium.webdriver.common.by import By
from selenium.webdriver.common.keys import Keys

HERE = Path(__file__).parent
AT = "http://127.0.0.1:5299"
tests = []


def test(f):
    tests.append(f)
    return f


class Page:
    def __init__(self, d, path="/", w=1280, h=800):
        self.d = d
        d.get("about:blank")
        d.set_window_size(w, h)
        d.get(AT + path)
        # On the home page the engine starts when its section comes near.
        near = "if (location.pathname === '/' && !window.theatre?.state?.s) document.querySelector('#theatre').scrollIntoView(); "
        self.until(near + "return document.readyState === 'complete' && !!window.theatre?.state.s && theatre.run.events.length > 0", 30)

    def js(self, code, *a):
        return self.d.execute_script(code, *a)

    def later(self, code):
        """Waits for a promise."""
        r = self.d.execute_async_script(f"const done = arguments[arguments.length - 1]; (async () => {{ {code} }})().then((v) => done([v ?? null]), (e) => done(String(e)));")
        assert isinstance(r, list), r
        return r[0]

    def until(self, code, s=15):
        end = time.time() + s
        while not self.js(code):
            assert time.time() < end, f"never: {code[:150]}"
            time.sleep(.05)

    def press(self, css, text=""):
        """The button the visitor sees with these words, pressed as the browser would press it."""
        end = time.time() + 15
        while True:
            for e in self.d.find_elements(By.CSS_SELECTOR, css):
                try:
                    if text in e.text and e.is_displayed() and e.is_enabled():
                        self.js("arguments[0].scrollIntoView({ block: 'nearest', inline: 'nearest' })", e)
                        return e.click()
                except (StaleElementReferenceException, ElementNotInteractableException):
                    break  # the row was drawn again meanwhile, or isn't in its place yet
            assert time.time() < end, f"no {css} with “{text}”"
            time.sleep(.05)

    def step(self, text):
        self.press(".th-steps button", text)


@test
def the_opening_minute(d):
    x = Page(d)
    x.step("Take Lia offline")
    x.until("return !theatre.state.s.devices.find((d) => d.alias === 'lia.phone').signal")
    x.step("Also lose Mara’s confirmation")
    x.step("Send “They moved us to platform 4.”")
    x.until("return theatre.state.events.some((e) => e.kind === 'hook_hit') && theatre.state.events.some((e) => e.kind === 'accepted' && e.actor === 'mara.phone' && e.item === theatre.state.follow)", 40)
    m = x.js("return theatre.state.follow")
    x.step("Bring Lia back")
    x.until("return theatre.state.s.devices.find((d) => d.alias === 'lia.phone').messages.some((m) => m.id === theatre.state.follow)")
    x.step("Let Lia open the chat")
    x.step("Reply “I see you!”")
    n = x.js("return ['shown', 'appended'].map((k) => theatre.state.events.filter((e) => e.kind === k && e.item === arguments[0] && (k !== 'shown' || e.actor === 'lia.phone')).length)", m)
    assert n == [1, 1], n


@test
def every_written_scenario_ends_as_it_does_elsewhere(d):
    """The digest is over every event: one byte of difference between engines would show."""
    x = Page(d, "/sim/#platform-change")
    blocks = re.split(r"\n  \{\n", (HERE.parent / "src/story/experiments.ts").read_text().split("EXPERIMENTS: Experiment[] = [")[1])[1:]
    ids = [re.search(r'id: "([\w-]+)", journey', b).group(1) for b in blocks]
    ran = {}
    for i, b in zip(ids, blocks):
        for s in dict.fromkeys(re.findall(r'scenario: "([\w-]+)"', b)):
            x.js("theatre.play(arguments[0], arguments[1])", i, s)
            o, quiet, digest = x.later("theatre.run.pause(); await theatre.run.runTo(300000); for (let n = 0; n < 40 && !theatre.run.quiet; n++) await theatre.run.runTo(theatre.run.now + 100000000); const r = await theatre.run.judge(); return [r.outcome, theatre.run.quiet, await theatre.run.digest()];")
            assert o == "passed" and quiet, (s, o, quiet)
            assert re.fullmatch(r"[0-9a-f]{32}", str(digest)), digest
            ran[s] = digest
    written = {f.stem for f in (HERE.parents[2] / "tests/simulation/scenarios").glob("*.json")}
    assert set(ran) == written, written ^ set(ran)
    out = os.environ.get("DIGESTS")
    if out:
        there = Path(out)
        if there.exists():
            assert json.loads(there.read_text()) == ran, "another engine had other events"
        there.write_text(json.dumps(ran, indent=1, sort_keys=True))


@test
def the_screen_works(d):
    x = Page(d, "/sim/#platform-change")
    x.js("theatre.select('mara.phone')")
    time.sleep(.6)
    x.press(".screen button", "Which end of the train?")
    x.until("return [...document.querySelectorAll('.b.out .b-text')].some((b) => b.textContent.includes('Which end'))")
    x.press('.screen button[aria-label="Video call Platform six"]')
    x.step("Answer on")
    x.until("return theatre.state.s.devices.filter((d) => d.call?.phase === 'connected').length === 2")
    x.until("return !!document.querySelector('.ca-tile')")


@test
def the_keyboard_is_enough(d):
    x = Page(d, "/sim/#platform-change")
    x.js("theatre.run.pause()")
    x.js("document.querySelector('[data-tool=lever]').focus()")
    d.switch_to.active_element.send_keys(Keys.ENTER)
    x.until("return document.querySelector('.th').dataset.tool === 'lever'")
    d.switch_to.active_element.send_keys(Keys.ESCAPE)
    x.until("return !document.querySelector('.th').dataset.tool")
    x.js("document.querySelector('.stage-tags .tag[data-device=\"lia.phone\"], .pp-who button:nth-child(2)').focus()")
    d.switch_to.active_element.send_keys(Keys.ENTER)
    x.until("return theatre.state.device?.startsWith('lia') ?? document.querySelector('.pp-who [aria-pressed=true]').textContent === 'Lia'")


@test
def it_fits(d):
    for path in ["/", "/sim/#platform-change"]:
        for w, h in [(500, 844), (768, 1024), (1024, 768), (1440, 900)]:
            x = Page(d, path, w, h)
            wide = x.js("return [document.documentElement.scrollWidth, innerWidth]")
            assert wide[0] <= wide[1], (path, w, wide)
    x = Page(d, "/sim/#platform-change", 1280, 800)
    seen = x.js("return [...document.querySelectorAll('.th-bar button, .th-steps button, .screen')].filter((e) => { const b = e.getBoundingClientRect(); return b.width < 1 || b.right > innerWidth + 1 || b.bottom > innerHeight + 1; }).map((e) => e.className + e.textContent.slice(0, 30))")
    assert not seen, seen


@test
def the_pages_open(d):
    d.get(AT + "/")
    for path in ["/how-it-works/", "/privacy/", "/reliability/", "/get/", "/help/", "/security/", "/nothing-here"]:
        d.get(AT + path)
        assert len(d.find_elements(By.CSS_SELECTOR, "h1")) == 1 and d.execute_script("return document.documentElement.scrollWidth <= innerWidth"), path


def firefox():
    from selenium.webdriver.firefox.options import Options
    from selenium.webdriver.firefox.service import Service
    exe = os.environ.get("FIREFOX") or shutil.which("firefox")
    if not exe:
        return None
    o = Options()
    o.binary_location = exe
    o.add_argument("-headless")
    return webdriver.Firefox(options=o, service=Service(os.environ.get("GECKODRIVER") or shutil.which("geckodriver")))


def webkit():
    from selenium.webdriver.webkitgtk.options import Options
    from selenium.webdriver.webkitgtk.service import Service
    exe = os.environ.get("MINIBROWSER")
    if not exe:
        return None
    o = Options()
    o.binary_location = exe
    o.add_argument("--automation")
    return webdriver.WebKitGTK(options=o, service=Service(shutil.which("WebKitWebDriver")))


def main():
    want = sys.argv[1:]
    engines = [e for e in (firefox, webkit) if e.__name__ in want or not {"firefox", "webkit"} & set(want)]
    names = [w for w in want if w not in ("firefox", "webkit")]
    server = subprocess.Popen(["node", str(HERE / "serve.mjs"), "5299"], stdout=subprocess.PIPE)
    server.stdout.readline()
    bad = 0
    try:
        for make in engines:
            d = make()
            if not d:
                print(f"skip  {make.__name__}: not named, nothing was tested in it")
                continue
            d.set_script_timeout(120)
            c = d.capabilities
            print(f"{c.get('browserName')} {c.get('browserVersion')}")
            for t in tests:
                if names and not any(n in t.__name__ for n in names):
                    continue
                at = time.time()
                try:
                    t(d)
                    print(f"ok    {t.__name__} ({time.time() - at:.1f} s)")
                except Exception as e:  # noqa: BLE001 - every failure is reported
                    bad += 1
                    print(f"FAIL  {t.__name__}: {type(e).__name__}: {str(e)[:700]}")
                shot = os.environ.get("SHOTS")
                if shot:
                    d.save_screenshot(f"{shot}/{make.__name__}-{t.__name__}.png")
            d.quit()
    finally:
        server.terminate()
    sys.exit(1 if bad else 0)


main()
