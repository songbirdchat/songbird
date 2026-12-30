"""The built site in a browser. Run `npm run build` first; needs Python's playwright and a Chromium
(CHROME names another one). `python3 tests/site.py [name…]` runs the tests whose names contain one."""
import json, os, re, subprocess, sys, time
from pathlib import Path
from playwright.sync_api import sync_playwright

HERE = Path(__file__).parent
ROOT = HERE.parent.parent.parent
AT = "http://127.0.0.1:5299"
G = "platform-six"
tests, failed = [], []


def test(f):
    tests.append(f)
    return f


def until(p, code, ms=15000):
    """Asks again and again from outside: the page's policy forbids what `wait_for_function` does."""
    end = time.time() + ms / 1000
    while not p.evaluate(code):
        if time.time() > end:
            raise AssertionError(f"never: {code[:160]}")
        p.wait_for_timeout(40)


class Page:
    """A page that writes down what goes wrong in it, and everything it asks for."""

    def __init__(self, browser, path="/", w=1280, h=800, **more):
        self.context = browser.new_context(viewport={"width": w, "height": h}, **more)
        self.p = self.context.new_page()
        self.wrong, self.asked = [], []
        self.p.on("console", lambda m: self.wrong.append(m.text) if m.type == "error" else None)
        self.p.on("pageerror", lambda e: self.wrong.append(str(e)))
        self.p.on("request", lambda r: self.asked.append((r.url, r.post_data or "")))
        self.p.goto(AT + path)

    def __enter__(self):
        return self

    def __exit__(self, kind, *_):
        self.context.close()
        if kind is None:
            assert not self.wrong, self.wrong[:4]
            away = [u for u, _ in self.asked if not u.startswith((AT, "data:", "blob:"))]
            assert not away, f"asked elsewhere: {away[:3]}"

    def js(self, code, arg=None):
        return self.p.evaluate(code, arg)

    def until(self, code, ms=15000):
        until(self.p, code, ms)

    def ready(self):
        # On the home page the engine only starts when its section comes near.
        self.js("document.querySelector('.home-rest') && !window.theatre?.state?.s && document.querySelector('#theatre').scrollIntoView()")
        self.until("window.theatre?.state.s && window.theatre.run.events.length > 0")

    def caption(self):
        return self.p.locator(".th-caption").inner_text()

    def step(self, name):
        self.p.locator(".th-steps").get_by_role("button", name=name).click()


def lia(x):
    return x.js("theatre.state.s.devices.find((d) => d.alias === 'lia.phone')")


@test
def the_opening_minute(b):
    with Page(b) as x:
        x.ready()
        x.step("Take Lia offline")
        x.until("!theatre.state.s.devices.find((d) => d.alias === 'lia.phone').signal")
        x.until("document.querySelector('.th-caption').textContent.includes('no signal')")
        x.step("Also lose Mara’s confirmation")
        x.step("Send “They moved us to platform 4.”")
        x.until("theatre.state.events.some((e) => e.kind === 'hook_hit') && theatre.state.events.some((e) => e.kind === 'accepted' && e.actor === 'mara.phone' && e.item === theatre.state.follow)", 40000)
        moved = x.js("theatre.state.follow")
        assert all(m["id"] != moved for m in lia(x)["messages"]), "it can't be there yet"
        x.step("Bring Lia back")
        x.until("theatre.state.s.devices.find((d) => d.alias === 'lia.phone').messages.some((m) => m.id === theatre.state.follow)")
        x.step("Let Lia open the chat")
        x.step("Reply “I see you!”")
        copies = x.js("theatre.state.events.filter((e) => e.kind === 'shown' && e.actor === 'lia.phone' && e.item === %s).length" % json.dumps(moved))
        stored = x.js("theatre.state.events.filter((e) => e.kind === 'appended' && e.item === %s).length" % json.dumps(moved))
        assert (copies, stored) == (1, 1), (copies, stored)
        x.until("theatre.state.s.devices.find((d) => d.alias === 'mara.phone').messages.find((m) => m.id === %s).status === 'delivered'" % json.dumps(moved))
        x.p.locator(".th-steps").get_by_role("button", name="See what the service saw").wait_for(timeout=8000)


@test
def the_home_run_grows_into_the_simulator_and_back(b):
    with Page(b) as x:
        x.ready()
        x.step("Take Lia offline")
        before = x.js("theatre.state.events.length")
        x.p.get_by_role("link", name="Open simulator").click()
        assert x.p.url == AT + "/sim/" and x.p.locator(".th-bar").is_visible()
        assert x.js("theatre.state.events.length") >= before and not lia(x)["signal"]
        x.p.go_back()
        x.p.get_by_role("heading", name="Don’t take our word for it.").wait_for()
        assert x.js("Math.abs(document.querySelector('#live').getBoundingClientRect().top) < innerHeight"), "back where they were"
        assert not lia(x)["signal"], "still the same run"
    with Page(b, "/#chats") as x:
        x.p.wait_for_timeout(600)
        x.ready()
        x.p.get_by_role("link", name="Open simulator").click()
        x.p.go_back()
        x.p.wait_for_timeout(500)
        assert x.js("Math.abs(document.querySelector('#live').getBoundingClientRect().top) < innerHeight"), "and not at the part the address names"


@test
def the_home_page_tells_the_whole_of_it(b):
    with Page(b) as x:
        x.p.wait_for_timeout(1200)
        assert not [u for u, _ in x.asked if ".wasm" in u], "the engine waits until someone comes near it"
        assert x.p.get_by_role("heading", name="Private conversations. Even on the move.").is_visible()
        for name in ["All you need is a name.", "Say it, show it, settle it.", "Calls with everyone in them.", "Stories, for a day.", "Start on the phone. Finish at the desk.", "We carry it. We can’t read it.",
                     "Keep your backup where you like.", "Open source, from the app to the server.", "Made in Europe.", "How it compares.", "Being safe is free.", "Fair questions", "Come along."]:
            assert x.p.get_by_role("heading", name=name).count() == 1, name
        phone, seen = x.p.locator("[data-chat]"), set()
        for pick in x.p.locator("[data-picks] button").all():
            pick.click()
            x.p.wait_for_timeout(700)
            assert pick.get_attribute("aria-pressed") == "true"
            seen.add(phone.inner_html())
        assert len(seen) == 6, "every feature shows something of its own"
        note, places = x.p.locator("[data-locker-note]"), set()
        for door in x.p.locator("[data-lockers] button").all():
            door.click()
            assert x.p.locator("[data-lockers] [aria-pressed=true]").count() == 1
            places.add(note.inner_text())
        assert len(places) == 4, places
        table = x.p.locator("#compare table")
        assert table.locator("thead th").all_inner_texts() == ["Songbird", "Signal", "WhatsApp", "Telegram"]
        assert all(row.locator("td").count() == 4 for row in table.locator("tbody tr").all())
        for link in x.js("[...document.querySelectorAll('main a[href*=\"#\"]')].map((a) => a.hash.slice(1)).filter(Boolean)"):
            assert x.js("(id) => !!document.getElementById(id)", link), f"no #{link}"
    for w, h in [(1280, 800), (390, 844)]:
        with Page(b, "/#compare", w, h) as x:
            x.p.wait_for_timeout(900)
            assert -5 <= x.js("document.querySelector('#compare').getBoundingClientRect().top") <= 120, "a link to a place goes to it"


@test
def every_experiment_plays_to_its_end_and_keeps_the_rules(b):
    with Page(b, "/sim/#platform-change") as x:
        x.ready()
        ids = re.findall(r'^    id: "([\w-]+)", journey', (HERE.parent / "src/story/experiments.ts").read_text(), re.M)
        assert len(ids) == 19
        ran = set(re.findall(r'scenario: "([\w-]+)"', (HERE.parent / "src/story/experiments.ts").read_text()))
        there = {f.stem for f in (ROOT / "tests/simulation/scenarios").glob("*.json")}
        assert ran == there, f"scenarios without a way in: {there ^ ran}"
        blocks = re.split(r"\n  \{\n", (HERE.parent / "src/story/experiments.ts").read_text().split("EXPERIMENTS: Experiment[] = [")[1])[1:]
        digests = {}
        for i, block in zip(ids, blocks):
            for s in dict.fromkeys(re.findall(r'scenario: "([\w-]+)"', block)):
                x.js("([i, s]) => theatre.play(i, s)", [i, s])
                end = x.js("async () => { theatre.run.pause(); await theatre.run.runTo(300_000); for (let n = 0; n < 40 && !theatre.run.quiet; n++) await theatre.run.runTo(theatre.run.now + 100_000_000); const r = await theatre.run.judge(); return [r.outcome, r.because, theatre.run.events.length, theatre.run.quiet, await theatre.run.digest()]; }")
                assert end[0] == "passed" and end[3], f"{s}: {end}"
                digests[s] = end[4]
                x.p.wait_for_timeout(60)
                assert x.caption() and "undefined" not in x.p.locator("body").inner_text(), s
    # tests/engines.py compares the other browsers with these.
    if os.environ.get("DIGESTS"):
        Path(os.environ["DIGESTS"]).write_text(json.dumps(digests, indent=1, sort_keys=True))


@test
def every_event_has_words(b):
    kinds = set(re.findall(r'= "(\w+)" @', (ROOT / "crates/sim-core/src/event.rs").read_text()))
    said = set(re.findall(r"^  (\w+): \(", (HERE.parent / "src/story/tell.ts").read_text(), re.M))
    assert kinds == said, kinds ^ said


@test
def nothing_leaves_the_page(b):
    word = "SENTINELWORDS"
    with Page(b, "/sim/#platform-change", permissions=["clipboard-read", "clipboard-write"]) as x:
        x.ready()
        x.js("theatre.select('mara.phone')")
        x.p.wait_for_timeout(300)
        n = len(x.asked)
        x.p.get_by_role("textbox", name="Message").fill(word)
        x.p.get_by_role("textbox", name="Message").press("Enter")
        x.p.locator(".b-text", has_text=word).wait_for()
        x.p.get_by_role("button", name="Share").click()
        x.p.wait_for_timeout(400)
        link = x.js("navigator.clipboard.readText()")
        with x.p.expect_download() as d:
            x.js("theatre.save()")
        saved = Path(d.value.path()).read_text()
        replay = json.dumps(x.js("theatre.run.replay()"))
        for name, text in {"link": link, "file": saved, "replay": replay, "asked": json.dumps(x.asked), "stored": x.js("JSON.stringify([{ ...localStorage }, { ...sessionStorage }, document.cookie])"), "address": x.p.url}.items():
            assert word not in text, name
        assert len(x.asked) == n, x.asked[n:]
        with Page(b, link.removeprefix(AT)) as y:
            y.ready()
            y.until("theatre.state.s.devices.some((d) => d.messages.some((m) => m.fixture === 'typed'))")
            assert word not in y.p.locator("body").inner_text()


@test
def a_link_gives_the_same_run(b):
    with Page(b, "/sim/#did-it-send", permissions=["clipboard-read", "clipboard-write"]) as x:
        x.ready()
        x.js("async () => { theatre.run.pause(); await theatre.run.runTo(20_000); }")
        x.js("theatre.share()")
        x.p.wait_for_timeout(300)
        link, digest = x.js("navigator.clipboard.readText()"), x.js("theatre.run.digest()")
        with Page(b, link.removeprefix(AT)) as y:
            y.ready()
            y.js("async () => { theatre.run.pause(); await theatre.run.runTo(20_000); }")
            assert y.js("theatre.run.digest()") == digest


@test
def a_bad_link_says_why_and_runs_nothing(b):
    cases = {"r1.AAAA": "damaged", "r9.abcd": "another version", "r1." + "A" * 13000: "too long", "r1.!!": "damaged"}
    for link, why in cases.items():
        with Page(b, "/sim/#" + link) as x:
            x.p.get_by_role("alert").wait_for()
            assert why in x.p.get_by_role("alert").inner_text().lower(), link
    with Page(b, "/sim/#%") as x:
        x.p.locator(".ticket").first.wait_for()
    # Well packed, and still not a run: the engine's own parser refuses it.
    import base64, zlib
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    raw = c.compress(json.dumps({"schema": 1, "id": "x", "seed": "1", "world": "nowhere", "actions": [], "finish": {"max_events": 10}}).encode()) + c.flush()
    with Page(b, "/sim/#r1." + base64.urlsafe_b64encode(raw).decode().rstrip("=")) as x:
        assert "no world" in x.p.get_by_role("alert").inner_text().lower()


@test
def going_back_loses_nothing_until_something_else_is_done(b):
    with Page(b, "/sim/#platform-change") as x:
        x.ready()
        whole = x.js("async () => { theatre.run.pause(); await theatre.run.runTo(60_000); return theatre.run.digest(); }")
        x.js("async () => { await theatre.run.seek(12_000); await theatre.run.previous(); await theatre.run.step(); }")
        assert x.js("theatre.run.end") == 60000
        assert x.js("async () => { await theatre.run.seek(60_000); return theatre.run.digest(); }") == whole
        x.js("async () => { await theatre.run.seek(12_000); await theatre.branch(); }")
        x.js("async () => { await theatre.give({ op: 'reconnect', device: 'lia.phone' }); theatre.run.pause(); await theatre.run.runTo(60_000); }")
        assert x.js("theatre.run.digest()") != whole
        x.p.get_by_text("Two endings").wait_for()


@test
def the_whole_thing_by_keyboard(b):
    with Page(b, "/sim/") as x:
        x.p.locator(".ticket").nth(1).focus()
        x.p.keyboard.press("ArrowLeft")
        x.p.keyboard.press("Enter")
        x.p.get_by_role("button", name="Platform change").focus()
        x.p.keyboard.press("Enter")
        x.ready()
        x.p.locator(".board").wait_for(state="detached")
        x.p.locator(".tr-btn.main").focus()
        x.p.keyboard.press("Space")
        assert not x.js("theatre.run.playing")
        x.p.keyboard.press("2")
        assert x.p.locator('[data-tool="lever"][aria-pressed="true"]').count() == 1
        x.p.keyboard.press("Escape")
        assert x.p.locator('.tool[aria-pressed="true"]').count() == 0
        x.p.locator('[data-tool="lever"]').focus()
        x.p.keyboard.press("Enter")
        # The picture draws back first, for everyone to be in it.
        x.p.locator('.tag[data-device="noa.phone"]').wait_for()
        x.p.locator('.tag[data-device="noa.phone"]').focus()
        x.p.keyboard.press("Enter")
        x.until("!theatre.state.s.devices.find((d) => d.alias === 'noa.phone').signal")
        x.p.locator("#tab-story").focus()
        x.p.keyboard.press("ArrowRight")
        assert x.p.locator("#tab-device").get_attribute("aria-selected") == "true"


@test
def the_tools_do_what_they_say(b):
    with Page(b) as x:
        x.ready()
        x.js("theatre.setMode('full')")
        def use(tool, on, choice=None):
            x.p.locator(f'[data-tool="{tool}"]').click()
            x.p.locator(f'.tag[data-device="{on}"]').click()
            if choice:
                x.p.get_by_role("menuitem", name=choice).click()
            x.p.wait_for_timeout(250)
        x.js("theatre.select('mara.phone')")
        x.p.wait_for_timeout(800)
        use("punch", "mara.phone", "Stored it")
        assert x.js("theatre.state.s.faults.length") == 1
        use("watch", "mara.phone", "Very slow")
        assert x.js("theatre.state.s.devices.find((d) => d.alias === 'mara.phone').link.latency_ms") == 2000
        use("lever", "mara.phone")
        assert not x.js("theatre.state.s.devices.find((d) => d.alias === 'mara.phone').signal")
        use("switch", "mara.phone", "Close the app")
        assert x.js("theatre.state.s.devices.find((d) => d.alias === 'mara.phone').app") == "stopped"
        x.p.get_by_role("button", name="Start the app").first.click()
        x.js("theatre.give({ op: 'heal' })")
        x.until("theatre.state.s.devices.every((d) => !d.linked || d.connected) && theatre.state.s.faults.length === 0")


@test
def a_chat_a_photo_and_a_call_from_the_screen(b):
    with Page(b) as x:
        x.ready()
        x.js("theatre.setMode('full'); theatre.select('mara.phone')")
        s = x.p.locator(".screen")
        s.get_by_role("button", name="Which end of the train?").click()
        x.p.locator(".b.out .b-text", has_text="Which end of the train?").wait_for()
        s.get_by_role("button", name=re.compile("More about “Which end")).click()
        s.get_by_role("button", name="Like it").click()
        x.p.locator(".b-hearts").wait_for()
        s.get_by_role("button", name=re.compile("More about “Which end")).click()
        s.get_by_role("button", name="Change the words").click()
        s.get_by_role("textbox").fill("Front or back?")
        s.get_by_role("textbox").press("Enter")
        x.p.locator(".b.out .b-text", has_text="Front or back?").wait_for()
        assert "edited" in x.p.locator(".b.out", has_text="Front or back?").inner_text()
        s.get_by_role("button", name="Send a photo").click()
        x.until("theatre.state.s.devices.filter((d) => d.messages.some((m) => m.file?.state === 'ready')).length === 7", 40000)
        s.get_by_role("button", name="Video call Platform six").click()
        x.p.locator(".th-steps").get_by_role("button", name=re.compile("Answer on")).click(timeout=5000)
        x.until("theatre.state.s.devices.filter((d) => d.call?.phase === 'connected').length === 2")
        x.p.locator("#theatre .ca-tile").first.wait_for()
        x.p.locator(".th-steps").get_by_role("button", name=re.compile("signal")).click()
        x.p.locator("#theatre .ca-tile.stale").first.wait_for()
        assert "Nothing new for" in x.p.locator("#theatre .ca-gone").first.inner_text()


@test
def the_services_view_has_no_names(b):
    with Page(b, "/sim/#group-video") as x:
        x.ready()
        x.js("async () => { theatre.run.pause(); await theatre.run.runTo(20_000); }")
        view = json.dumps(x.js("theatre.run.serviceView()")).lower()
        for no in ["mara", "lia", "sami", "noa", "platform", "phone", "laptop", "fixture", "author", "member"]:
            assert no not in view, no
        x.js("theatre.tab('privacy')")
        x.p.get_by_text("Group logs").wait_for()
        pane = x.p.locator(".in-raw").all_inner_texts()
        assert not re.search(r"Mara|Lia|Sami|Noa|Platform", " ".join(pane))


@test
def without_wasm_it_says_so(b):
    c = b.new_context()
    p = c.new_page()
    p.route("**/*.wasm", lambda r: r.abort())
    p.goto(AT + "/")
    p.locator("#theatre").scroll_into_view_if_needed()
    p.get_by_role("alert").wait_for()
    assert "didn’t start" in p.get_by_role("alert").inner_text()
    assert p.get_by_role("link", name="See recorded results").is_visible()
    c.close()


RUNS = [f"/reliability/runs/{f.stem}/" for f in (HERE.parent / "evidence").glob("*.json")]
WIDTHS = [(320, 640), (390, 844), (430, 932), (768, 1024), (1024, 768), (1280, 720), (1440, 900), (1920, 1080), (844, 390)]
FLOWS = """() => { const w = document.documentElement.clientWidth; const bad = [];
  for (const e of document.querySelectorAll('body *')) { const r = e.getBoundingClientRect(); if (!r.width || !r.height || getComputedStyle(e).visibility === 'hidden') continue;
    if (e.matches('button, a.btn, input, select, summary, h1, .th-caption') && !e.closest('.th-stage .stage, .screen, .co-chips, .in-tabs, .th-steps, .rail, .tr-marks, .skip, .scroll, .picks') && (r.right > w + 1 || r.left < -1)) bad.push(`${e.className || e.tagName} ${Math.round(r.left)}..${Math.round(r.right)}`); }
  return { over: document.documentElement.scrollWidth - w, bad: bad.slice(0, 5) }; }"""


@test
def it_fits_every_width(b):
    for w, h in WIDTHS:
        for path in ["/", "/sim/", "/sim/#group-video", "/how-it-works/", "/privacy/", "/reliability/", *RUNS, "/get/", "/nowhere"]:
            x = Page(b, path, w, h)
            if path in ("/", "/sim/#group-video"):
                x.ready()
            x.p.wait_for_timeout(150)
            got = x.js(FLOWS)
            assert got["over"] <= 0 and not got["bad"], f"{path} at {w}: {got}"
            x.context.close()


@test
def thumbs_can_hit_it_and_it_all_has_names(b):
    check = """() => { const bad = []; for (const e of document.querySelectorAll('button, a[href], input, select, summary, [role=tab]')) { const r = (e.matches('input') && e.closest('label') || e).getBoundingClientRect(); const s = getComputedStyle(e); if (!r.width || s.visibility === 'hidden' || e.closest('[hidden], [inert]') || e.classList.contains('skip')) continue;
      const name = (e.getAttribute('aria-label') || e.textContent || e.title || e.placeholder || '').trim(); if (!name && !e.labels?.length) bad.push(`no name: ${e.outerHTML.slice(0, 90)}`);
      if (e.closest('.screen, article p, article li, article td, .in-note, .in-part > p, .foot p, .said, .front p, .fr-than details li') || e.matches('.b-more')) continue; if (r.height < 40 && !e.closest('.toc, .foot')) bad.push(`${Math.round(r.width)}×${Math.round(r.height)} ${name}`); }
      const ids = [...document.querySelectorAll('[id]')].map((e) => e.id); for (const i of new Set(ids)) if (ids.filter((x) => x === i).length > 1) bad.push(`id twice: ${i}`); return bad; }"""
    for path in ["/", "/sim/", "/sim/#platform-change", "/privacy/"]:
        with Page(b, path, 390, 844, has_touch=True, is_mobile=True) as x:
            if path in ("/", "/sim/#platform-change"):
                x.ready()
            x.p.wait_for_timeout(300)
            for tab in ["story", "device", "world", "trace", "privacy", "evidence"] if "#" in path else [None]:
                if tab:
                    x.js("(t) => theatre.tab(t)", tab)
                    x.p.wait_for_timeout(300)
                assert not x.js(check), (path, tab, x.js(check)[:6])


CONTRAST = """() => {
  const c = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  const rgba = (v) => { c.clearRect(0, 0, 1, 1); c.fillStyle = v; c.fillRect(0, 0, 1, 1); const d = c.getImageData(0, 0, 1, 1).data; return [d[0], d[1], d[2], d[3] / 255]; };
  const over = (a, b) => a.slice(0, 3).map((v, i) => v * a[3] + b[i] * (1 - a[3]));
  const lum = (v) => { const [r, g, b] = v.map((x) => (x /= 255) <= .04045 ? x / 12.92 : ((x + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * b; };
  const bad = [], walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n; (n = walk.nextNode());) {
    const e = n.parentElement, s = getComputedStyle(e);
    if (!n.data.trim() || !e.checkVisibility({ opacityProperty: true, visibilityProperty: true }) || e.closest('svg, script, style, noscript, .skip, :disabled, [aria-disabled=true]')) continue;
    // From the first solid ground upwards. A picture as ground is for the eye to judge.
    const layers = []; let g = e, picture = false;
    for (; g; g = g.parentElement) { const t = getComputedStyle(g); if (t.backgroundImage !== 'none') { picture = true; break; } const v = rgba(t.backgroundColor); if (v[3]) layers.push(v); if (v[3] === 1) break; if (g.matches('.th-over, .hero-copy, .ca')) { picture = true; break; } }
    if (picture || !layers.length || layers.at(-1)[3] < 1) continue;
    const ground = layers.reduceRight((b, a) => over(a, b), [255, 255, 255]), ink = over(rgba(s.color), ground);
    const [a, b] = [lum(ink), lum(ground)].sort((x, y) => y - x), k = (a + .05) / (b + .05);
    const size = parseFloat(s.fontSize), big = size >= 24 || (size >= 18.66 && Number(s.fontWeight) >= 700);
    if (k < (big ? 3 : 4.5)) bad.push(`${k.toFixed(2)} “${n.data.trim().slice(0, 30)}” ${e.className || e.tagName}`);
  }
  return [...new Set(bad)];
}"""


@test
def every_word_can_be_told_from_its_ground(b):
    wrong = []
    for scheme in ["light", "dark"]:
        for path in ["/", "/sim/", "/how-it-works/", "/privacy/", "/reliability/", *RUNS, "/get/", "/help/", "/security/", "/nowhere", "/sim/#group-video"]:
            with b.new_context(viewport={"width": 1280, "height": 800}, color_scheme=scheme) as c:
                p = c.new_page()
                p.goto(AT + path)
                p.wait_for_timeout(200)
                tabs = ["story", "device", "world", "trace", "privacy", "evidence"] if "#" in path else [None]
                if "#" in path:
                    until(p, "window.theatre?.state.s && theatre.run.events.length > 0")
                    p.evaluate("async () => { theatre.run.pause(); await theatre.run.runTo(12_000); }")
                for tab in tabs:
                    if tab:
                        p.evaluate("(t) => theatre.tab(t)", tab)
                        p.wait_for_timeout(200)
                    bad = p.evaluate(CONTRAST)
                    wrong += [(scheme, path, tab, x) for x in bad]
    assert not wrong, wrong[:20]


@test
def at_twice_the_size_it_is_all_there(b):
    """A window of 1280 × 800 at 200 % is one of 640 × 400."""
    for path in ["/", "/sim/#platform-change", "/privacy/"]:
        with Page(b, path, 640, 400, device_scale_factor=2) as x:
            if path != "/privacy/":
                x.ready()
                x.step("Take Lia offline" if path == "/" else "Pause")
            assert x.js("document.documentElement.scrollWidth <= innerWidth"), path


@test
def with_reduced_motion_nothing_moves_by_itself(b):
    with Page(b, "/sim/", reduced_motion="reduce") as x:
        x.p.locator(".ticket").first.click()
        x.p.get_by_role("button", name="Platform change").click()
        x.p.locator(".board").wait_for(state="detached")
        x.ready()
        x.js("theatre.run.pause()")
        a = x.p.locator(".stage-svg [data-train]").get_attribute("transform")
        x.js("theatre.run.runTo(theatre.run.now + 3000)")
        x.p.wait_for_timeout(200)
        assert x.p.locator(".stage-svg [data-train]").get_attribute("transform") == a
        assert x.js("document.getAnimations().filter((a) => a.playState === 'running').length") == 0


@test
def paused_it_holds_still_and_a_seek_draws_the_same_picture(b):
    with Page(b, "/sim/#lost-ack-one-copy") as x:
        x.ready()
        x.js("async () => { theatre.run.pause(); await theatre.run.runTo(2_800); }")
        x.p.wait_for_timeout(900)
        pose = "[...document.querySelectorAll('.stage-svg [data-person], .letters > g')].map((e) => e.outerHTML.replace(/fig\\d+/g, '')).join('')"
        a = x.js(pose)
        x.p.wait_for_timeout(400)
        assert x.js(pose) == a
        x.js("async () => { await theatre.run.runTo(9_000); await theatre.run.seek(2_800); }")
        x.p.wait_for_timeout(300)
        assert x.js(pose) == a, "the picture is made of the time and the events alone"


@test
def a_demo_has_its_height_before_it_is_ready(b):
    tall = "() => [...document.querySelectorAll('[data-show]')].map((x) => Math.round(x.getBoundingClientRect().height))"
    for w, h in WIDTHS:
        for path in ("/", "/how-it-works/"):
            with Page(b, path, w, h) as x:
                x.p.wait_for_timeout(150)
                before = x.js(tall)
                for i in range(len(before)):
                    x.js(f"document.querySelectorAll('[data-show]')[{i}].scrollIntoView({{ behavior: 'instant' }})")
                    x.until(f"!document.querySelectorAll('[data-show]')[{i}].hasAttribute('aria-busy')")
                assert x.js(tall) == before, f"{path} at {w}"


@test
def turned_while_paused_it_frames_the_same_as_when_opened_so(b):
    seen = "document.querySelector('.stage-svg').getAttribute('viewBox')"
    with Page(b, "/sim/#a-tap-on-the-shoulder", 1280, 800) as x, Page(b, "/sim/#a-tap-on-the-shoulder", 390, 844) as y:
        for page in (x, y):
            page.ready()
            page.js("async () => { theatre.run.pause(); await theatre.run.runTo(2_000); }")
            page.p.wait_for_timeout(1_200)
        wide = x.js(seen)
        x.p.set_viewport_size({"width": 390, "height": 844})
        x.p.wait_for_timeout(1_200)
        assert x.js(seen) == y.js(seen)
        x.p.set_viewport_size({"width": 1280, "height": 800})
        x.p.wait_for_timeout(1_200)
        assert x.js(seen) == wide


@test
def speed_and_weight(b):
    out = {}
    for name, w, h, slow in [("computer", 1440, 900, 1), ("phone, processor 4 times slower", 390, 844, 4)]:
        c = b.new_context(viewport={"width": w, "height": h}, has_touch=slow > 1, is_mobile=slow > 1)
        p = c.new_page()
        s = c.new_cdp_session(p)
        s.send("Emulation.setCPUThrottlingRate", {"rate": slow})
        p.add_init_script("window.__v={cls:0,lcp:0,long:[]};new PerformanceObserver(l=>{for(const e of l.getEntries())if(!e.hadRecentInput)__v.cls+=e.value}).observe({type:'layout-shift',buffered:true});new PerformanceObserver(l=>{__v.lcp=l.getEntries().at(-1).startTime}).observe({type:'largest-contentful-paint',buffered:true});new PerformanceObserver(l=>{for(const e of l.getEntries())__v.long.push(e.duration)}).observe({type:'longtask',buffered:true})")
        p.goto(AT + "/")
        p.wait_for_timeout(2500)
        weight = "Math.round(performance.getEntriesByType('resource').concat(performance.getEntriesByType('navigation')).reduce((n, e) => n + e.encodedBodySize, 0) / 1024)"
        page, near = p.evaluate(weight), p.evaluate("document.querySelector('#theatre').scrollIntoView(), performance.now()")
        until(p, "window.theatre?.run.events.length > 0", 30000)
        begin = p.evaluate("performance.now()") - near
        p.wait_for_timeout(1500)
        first = p.evaluate("({ ...__v, long: __v.long.length, worst: Math.max(0, ...__v.long) })")
        p.evaluate("theatre.setMode('full'); theatre.play('group-video')")
        frames = p.evaluate("""() => new Promise((ok) => { const t = []; let last = performance.now(); const end = last + 7000; const f = (n) => { t.push(n - last); last = n; n < end ? requestAnimationFrame(f) : ok(t); }; requestAnimationFrame(f); })""")
        frames.sort()
        kb = p.evaluate(weight)
        out[name] = {"largest paint, ms": round(first["lcp"]), "layout shift": round(first["cls"], 3), "engine ready after scrolling to it, ms": round(begin), "long tasks at the start": first["long"], "longest, ms": round(first["worst"]),
                     "frame, median ms": round(frames[len(frames) // 2], 1), "frame, 95 of 100 under, ms": round(frames[int(len(frames) * .95)], 1), "frames over 50 ms": sum(f > 50 for f in frames), "frames": len(frames), "KB, home page": page, "KB, with the live part (its Wasm not counted)": kb}
        c.close()
    print(json.dumps(out, indent=2))
    (HERE.parent / "tests/speed.json").write_text(json.dumps(out, indent=2) + "\n")
    assert all(v["layout shift"] <= .1 and v["largest paint, ms"] <= 2500 for v in out.values()), out


def main():
    want = sys.argv[1:]
    server = subprocess.Popen(["node", str(HERE / "serve.mjs"), "5299"], stdout=subprocess.PIPE)
    server.stdout.readline()
    try:
        with sync_playwright() as p:
            exe = os.environ.get("CHROME")
            b = p.chromium.launch(executable_path=exe, args=["--no-sandbox"] if os.geteuid() == 0 else [])
            for t in tests:
                if want and not any(w in t.__name__ for w in want):
                    continue
                at = time.time()
                try:
                    t(b)
                    print(f"ok    {t.__name__} ({time.time() - at:.1f} s)")
                except Exception as e:  # noqa: BLE001 - every failure is reported
                    failed.append(t.__name__)
                    print(f"FAIL  {t.__name__}: {type(e).__name__} line {e.__traceback__.tb_next.tb_lineno}: {str(e)[:900]}")
            b.close()
    finally:
        server.terminate()
    sys.exit(1 if failed else 0)


main()
