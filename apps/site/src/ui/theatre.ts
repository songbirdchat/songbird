// The live scene and everything around it, on the home page and at /sim. One run at a time; the
// page asks, the engine answers, and what is shown is always the engine's last answer.
import { Screen, forgetAnswers, fresh, isGroup } from "../app/screen";
import { Run, type Speed } from "../engine/run";
import type { Capabilities, Command, Report, Scenario, ServiceView, SimEvent, Snapshot } from "../engine/types";
import { evening } from "../stage/evening";
import { platform } from "../stage/platform";
import type { Setting } from "../stage/set";
import { Stage } from "../stage/stage";
import { tunnel } from "../stage/tunnel";
import { DEVICES, deviceName, forgetDrafts, nameOf, personOf } from "../story/cast";
import { EXPERIMENTS, OPENING, SCENARIOS, experiment, playing, type Experiment, type JourneyId } from "../story/experiments";
import { MARKS, behind, know, now } from "../story/tell";
import { Crowd } from "./crowd";
import { fill, h, icon, plural, say, span } from "./dom";
import { Inspector, facts, type Before, type Tab } from "./inspector";
import { decode, encode, withoutWords } from "./share";
import { TOOLS, type Tool } from "./tools";

const SETS: Record<JourneyId, () => Setting> = { platform, tunnel, evening };
const G = "platform-six";
export interface Step {
  name: string;
  act: () => void;
  main?: boolean;
}
interface Options {
  mode: "hero" | "full";
  /** Where the next steps stand on the home page. */
  slot?: HTMLElement | null;
}

export class Theatre {
  readonly node: HTMLElement;
  readonly run = new Run();
  onMode: (mode: "hero" | "full") => void = () => {};
  /** The run or the experiment changed: the address should say which. */
  onPlace: (experiment: string | undefined) => void = () => {};
  onBoard: () => void = () => {};

  #stage: Stage;
  #screen: Screen;
  #crowd: Crowd;
  #inspector: Inspector;
  #mode: "hero" | "full";
  #still: boolean;
  #steps: HTMLElement;
  #slot: HTMLElement | null | undefined;
  #foot = h("div", { class: "th-foot" });
  #caption = h("p", { class: "th-caption", role: "status" });
  #faults = h("button", { type: "button", class: "th-faults", hidden: true });
  #toast = h("p", { class: "th-toast", role: "status", hidden: true });
  #dock: HTMLElement;
  #people = h("div", { class: "th-people", role: "group", "aria-label": "Whose device" });
  #tray: HTMLElement;
  #hint = h("p", { class: "th-hint", role: "status", hidden: true });
  #menu = h("div", { class: "th-menu", role: "menu", hidden: true });
  #range = h("input", { type: "range", min: 0, max: 1000, step: 1, value: 0, "aria-label": "Time in this run" });
  #marks = h("div", { class: "tr-marks", "aria-hidden": "true" });
  #clock = h("output", { class: "tr-clock" });
  #playButton: HTMLButtonElement;
  #title = h("button", { type: "button", class: "th-title" });

  #s: Snapshot | undefined;
  #device = "lia.phone";
  #chat: string | null = G;
  #follow: string | undefined;
  #picked: number | undefined;
  #experiment: Experiment | undefined;
  #before: Before | undefined;
  #report: Report | undefined;
  #service: ServiceView | undefined;
  #caps: Capabilities | undefined;
  #digest = "";
  #set: JourneyId | undefined;
  #tool: Tool | undefined;
  #dirty = false;
  #asked = 0;
  #touched = false;
  #demo = 0;
  #seen = true;
  #resume = false;
  #texts = new Map<string, string>();

  constructor(node: HTMLElement, o: Options) {
    this.node = node;
    this.#mode = o.mode;
    const calm = matchMedia("(prefers-reduced-motion: reduce)");
    this.#still = calm.matches;
    addEventListener("resize", () => this.#set && this.#look(this.#at));
    this.#stage = new Stage(this.#still);
    this.#screen = new Screen({
      give: (c) => void this.give(c),
      show: (chat) => {
        this.#chat = chat;
        this.#draw();
      },
      follow: (id) => this.#followIt(id),
    });
    this.#screen.still = this.#still;
    calm.addEventListener("change", () => {
      this.#still = this.#stage.still = this.#screen.still = calm.matches;
    });
    this.#crowd = new Crowd((d) => this.select(d));
    this.#inspector = new Inspector({
      give: (c) => void this.give(c),
      device: (d) => this.select(d),
      follow: (id) => this.#followIt(id),
      pick: (e) => this.#pick(e),
      goto: (e) => void this.run.backTo(e),
      play: (x, s) => void this.play(x, s),
      heal: () => void this.give({ op: "heal" }),
      tab: (t) => this.tab(t),
    });
    this.#slot = o.slot;
    this.#steps = o.slot?.querySelector<HTMLElement>(".th-steps") ?? h("div", { class: "th-steps" });
    this.#dock = h("div", { class: "th-dock" }, this.#people, this.#screen.node);
    this.#tray = this.#makeTray();
    this.#playButton = this.#control("Play", "play", () => this.toggle());
    this.#playButton.classList.add("main");
    const stage = h("div", { class: "th-stage" }, this.#stage.node, this.#crowd.node, h("div", { class: "th-over" }, this.#caption, this.#faults), this.#tray, this.#hint, this.#menu, this.#dock, this.#toast);
    const grip = h("button", { type: "button", class: "sheet-grip", "aria-label": "Taller or smaller", onclick: () => this.#sheet() }, icon("down", 20));
    this.#inspector.node.prepend(grip);
    this.node.append(stage, this.#foot, this.#bar(), this.#inspector.node);
    this.#faults.addEventListener("click", () => this.tab("world"));
    this.#title.addEventListener("click", () => this.onBoard());
    this.#stage.onPick = (d) => this.#target(d);
    this.#wire();
    this.setMode(o.mode);
  }

  // ------------------------------------------------------------------ parts

  #control(name: string, i: string, act: () => void, text?: string): HTMLButtonElement {
    return h("button", { type: "button", class: "tr-btn", title: name, "aria-label": text ? undefined : name, onclick: act }, icon(i, 20), text ? h("span", {}, text) : null);
  }
  #speed = h("select", { class: "tr-speed", "aria-label": "Speed" }, ...["0.25", "1", "4", "16"].map((x) => h("option", { value: x, selected: x === "1" }, `${x}×`)));
  #bar() {
    const more = h("details", { class: "tr-more" }, h("summary", { "aria-label": "More", title: "More" }, icon("more", 20)), h("div", { class: "tr-pop" },
      ...([["Branch here", "branch", () => void this.branch()], ["Heal everything", "heal", () => void this.give({ op: "heal" })], ["Another roll of the dice", "dice", () => void this.reseed()], ["Start over", "again", () => void this.restart()], ["Copy a link to this run", "share", () => void this.share()], ["Save a summary", "save", () => void this.save()]] as [string, string, () => void][])
        .map(([n, i, act]) => h("button", { type: "button", onclick: () => { more.open = false; act(); } }, icon(i, 18), n))));
    more.addEventListener("focusout", (e) => { if (!more.contains(e.relatedTarget as Node)) more.open = false; });
    more.addEventListener("keydown", (e) => { if (e.key === "Escape" && more.open) { e.stopPropagation(); more.open = false; more.querySelector("summary")?.focus(); } });
    this.#speed.addEventListener("change", () => (this.run.speed = Number(this.#speed.value) as Speed));
    this.#range.addEventListener("input", () => {
      this.run.pause();
      void this.#seek(Number(this.#range.value));
    });
    return h("div", { class: "th-bar", role: "group", "aria-label": "Time" },
      this.#control("Start over", "again", () => void this.restart()), this.#control("One event back", "prev", () => void this.run.previous()), this.#playButton, this.#control("One event on", "next", () => void this.run.step()),
      h("div", { class: "tr-line" }, this.#marks, this.#range), this.#clock, this.#speed, this.#control("Copy a link to this run", "share", () => void this.share(), "Share"), more);
  }
  #seeking = false;
  #wanted: number | undefined;
  /** The last place asked for wins; those in between needn't be shown. */
  async #seek(t: number) {
    this.#wanted = t;
    if (this.#seeking) return;
    this.#seeking = true;
    while (this.#wanted !== undefined) {
      const to = this.#wanted;
      this.#wanted = undefined;
      await this.run.seek(to);
    }
    this.#seeking = false;
  }

  #makeTray() {
    const tray = h("div", { class: "th-tray", role: "toolbar", "aria-label": "Tools" });
    TOOLS.forEach((t, i) => {
      const b = h("button", { type: "button", class: "tool", "aria-pressed": "false", "aria-keyshortcuts": String(i + 1), data: { tool: t.id }, onclick: () => this.#take(this.#tool === t ? undefined : t) }, h("span", { class: "tool-name" }, t.verb));
      b.insertAdjacentHTML("afterbegin", `<svg viewBox="0 0 62 62" width="46" height="46" aria-hidden="true">${t.art}</svg>`);
      tray.append(b);
    });
    return tray;
  }
  /** Picks a tool up, or puts it back. */
  #take(t: Tool | undefined) {
    this.#tool = t;
    this.#menu.hidden = true;
    for (const b of this.#tray.children) b.setAttribute("aria-pressed", String((b as HTMLElement).dataset.tool === t?.id));
    this.node.dataset.tool = t?.id ?? "";
    this.#hint.hidden = !t;
    say(this.#hint, t ? `${t.hint} Escape puts it back.` : "");
    // Everyone who could be meant is in sight.
    if (t && !this.#narrow.matches) this.#look("all");
    else if (this.#s && this.#stage.aim === "all") this.#look(personOf(this.#device));
  }
  /** A device, or the signal box, was picked in the picture. */
  #target(d: string) {
    this.#touch();
    const t = this.#tool;
    if (!t) {
      if (d === "service") this.tab("world");
      else this.select(d);
      return;
    }
    const s = this.#s;
    const at = d === "service" ? "service" : s?.devices.find((x) => x.alias === d);
    if (!s || !at) return;
    const choices = t.choices(s, at);
    if (!choices.length) return this.#tell(d === "service" ? "This one works on a device. Pick a person or their laptop." : "That doesn’t work here.");
    if (choices.length === 1) {
      this.#take(undefined);
      void this.give(choices[0]!.commands);
      return;
    }
    const back = document.activeElement as HTMLElement | null;
    fill(this.#menu, h("p", {}, d === "service" ? "Songbird’s services" : deviceName(d)), ...choices.map((c) => h("button", { type: "button", role: "menuitem", onclick: () => { this.#take(undefined); void this.give(c.commands); back?.focus(); } }, h("b", {}, c.name), c.note ? h("span", {}, c.note) : null)));
    this.#menu.hidden = false;
    const [x, y] = this.#stage.spot(d);
    const box = this.#stage.node.getBoundingClientRect(), w = this.#menu.offsetWidth, tall = this.#menu.offsetHeight;
    this.#menu.style.left = `${Math.max(12, Math.min(box.width - w - 12, x - w / 2))}px`;
    this.#menu.style.top = `${Math.max(12, Math.min(box.height - tall - 12, y + 18))}px`;
    this.#menu.querySelector("button")?.focus();
  }

  #wire() {
    const r = this.run;
    r.onChange = (events, reset) => {
      const s = r.snapshot;
      if (!s) return;
      this.#s = s;
      for (const d of s.devices) for (const m of d.messages) this.#texts.set(m.id, m.fixture);
      know(this.#texts);
      if (s.devices.length <= 12) this.#stage.sync(s, events, reset);
      if (reset && this.#picked && this.#picked > r.events.length) this.#picked = undefined;
      this.#draw();
    };
    r.onFrame = (t) => {
      this.#stage.frame(t);
      this.#screen.frame(t);
      this.#time(t);
      // A sentence that counts seconds counts them.
      if (this.#s && t - this.#counted > 250 && this.#s.devices.some((d) => d.call?.reconnecting)) {
        this.#counted = t;
        say(this.#caption, now({ ...this.#s, now: t }, r.events, this.#follow));
      } else if (t < this.#counted) this.#counted = 0;
    };
    r.onPlaying = (on) => {
      this.#playButton.replaceChildren(icon(on ? "pause" : "play", 22));
      this.#playButton.title = on ? "Pause" : "Play";
      this.#playButton.setAttribute("aria-label", on ? "Pause" : "Play");
      this.#ask(true);
    };
    r.onSkip = (ms) => this.#tell(`${span(ms)} later…`, 1_600);
    this.node.addEventListener("pointerdown", () => this.#touch());
    this.node.addEventListener("keydown", (e) => {
      this.#touch();
      const at = e.target as HTMLElement;
      if (e.key === "Escape") {
        if (!this.#menu.hidden || this.#tool) {
          const id = this.#tool?.id;
          this.#take(undefined);
          this.#tray.querySelector<HTMLElement>(`[data-tool="${id}"]`)?.focus();
        }
        return;
      }
      if (e.metaKey || e.ctrlKey || e.altKey || at.closest("input, select, textarea, [role=tab], .in-pane, summary")) return;
      if (e.key === " " && !at.closest("button, a")) {
        e.preventDefault();
        this.toggle();
      } else if (/^[1-4]$/.test(e.key) && this.#mode === "full") this.#take(TOOLS[Number(e.key) - 1]);
      else if (e.key === "ArrowRight" && !at.closest(".screen")) void r.step();
      else if (e.key === "ArrowLeft" && !at.closest(".screen")) void r.previous();
    });
    // Nothing runs where nobody looks.
    new IntersectionObserver(([e]) => {
      this.#seen = e?.isIntersecting ?? true;
      if (!this.#seen && r.playing) {
        r.pause();
        this.#resume = true;
      } else if (this.#seen && this.#resume) {
        this.#resume = false;
        r.play();
      }
    }).observe(this.node);
  }
  #touch() {
    this.#touched = true;
    clearTimeout(this.#demo);
  }

  // ------------------------------------------------------------------ what a visitor does

  async give(c: Command | readonly Command[]): Promise<boolean> {
    this.#touch();
    const all = Array.isArray(c) ? (c as Command[]) : [c as Command];
    if (this.run.scripted) this.#keepEnding("As planned");
    let ok = 0;
    for (const x of all) {
      let no = await this.run.give(x);
      // The device is in the middle of something short: it does this right after.
      for (let n = 0; no?.includes("nothing else on its way") && n < 40; n++) {
        if (!this.run.playing) this.run.play();
        await new Promise((ok) => setTimeout(ok, 90));
        no = await this.run.give(x);
      }
      if (no) this.#tell(`Not now: ${no}.`);
      else ok++;
    }
    if (ok) {
      const last = all.at(-1)!;
      if (last.op === "send" || last.op === "send_file") this.#followIt(last.id);
      if (!this.run.playing) this.run.play();
    }
    return ok > 0;
  }
  #keepEnding(title: string) {
    if (!this.#s) return;
    this.#before = { title, rows: facts(this.#s, this.run.events, this.#follow) };
  }
  select(d: string, look = true) {
    const s = this.#s;
    const known = s?.devices.find((x) => x.alias === d);
    if (!known) return;
    const other = personOf(d) !== personOf(this.#device);
    this.#device = d;
    if (other || this.#chat === null) {
      const chats = Object.keys(known.groups);
      const last = known.messages.at(-1)?.chat;
      this.#chat = known.messages.some((m) => m.chat === this.#chat) ? this.#chat : (last ?? chats[0] ?? null);
    }
    this.#stage.select(d);
    if (look) this.#look(personOf(d));
    this.#draw();
  }
  /** The same line the styles draw. */
  #narrow = matchMedia("(max-width: 960px) and (not ((orientation: landscape) and (max-height: 520px)))");
  /** What was last asked to be seen. A turned screen shows the same, in its own way. */
  #at = "open";
  /** The picture is framed in what the copy and the phone leave free. */
  #frame() {
    const all = this.#stage.node.getBoundingClientRect();
    if (!all.width) return;
    const wide = !this.#narrow.matches, free = this.node.dataset.aim === "all";
    const copy = this.#mode === "hero" ? document.querySelector(".hero-copy")?.getBoundingClientRect() : undefined;
    const dock = this.#screen.node.getBoundingClientRect();
    this.#stage.cover(wide && copy ? Math.max(0, copy.right - all.left) : 0, wide && !free && !this.#crowded() ? Math.max(0, all.right - dock.left) : 0, !wide && !free && !this.#crowded() && dock.height ? Math.max(0, all.bottom - dock.top) : 0, wide ? 0 : 64);
  }
  #look(at: string) {
    this.#at = at;
    this.node.dataset.aim = at === "all" && !this.#crowded() ? "all" : "";
    this.#frame();
    const narrow = this.#narrow.matches;
    this.#stage.look(at === "all" || at === "open" ? (narrow && at === "open" ? personOf(this.#device) : at) : narrow || this.#mode === "full" ? at : "open");
  }
  #followIt(id: string | undefined) {
    this.#follow = this.#stage.follow = id;
    this.#draw();
  }
  #pick(e: number) {
    this.#picked = e;
    const ev = this.run.events[e - 1];
    const d = ev?.device?.includes(".") ? ev.device : ev?.actor.includes(".") ? ev.actor : undefined;
    if (d && d !== this.#device) this.select(d);
    else this.#draw();
  }
  toggle() {
    this.#resume = false;
    if (this.run.playing) this.run.pause();
    else this.run.play();
  }
  tab(t: Tab) {
    if (this.#mode === "hero") this.setMode("full");
    this.#inspector.show(t);
    this.node.dataset.sheet = this.node.dataset.sheet === "full" ? "full" : "half";
    this.#ask(true);
    this.#draw();
  }

  /** Plays an experiment from its start. */
  async play(id: string, scenario?: string) {
    const x = experiment(id);
    const s = SCENARIOS.get(scenario ?? x?.scenario ?? "");
    if (!x || !s) return;
    const same = this.#experiment === x;
    this.#experiment = x;
    this.#before = undefined;
    const variant = x.variants?.find((v) => v.scenario === s.id);
    this.#device = variant?.device ?? x.device;
    this.#chat = variant?.chat ?? x.chat;
    this.#follow = this.#stage.follow = s.actions.some((a) => "id" in a && a.id === x.follow) ? x.follow : s.actions.flatMap((a) => (a.op === "send" || a.op === "send_file" ? [a.id] : [])).at(0);
    await this.#open(s, x.journey, x.aim ?? "open");
    if (!same) this.#inspector.show("story");
    this.onPlace(id);
    this.run.play();
  }
  /** The home page's run: the opening conversation, and then whatever the visitor does. */
  async opening(at = 9_000) {
    this.#experiment = undefined;
    this.#before = undefined;
    this.#device = "lia.phone";
    this.#chat = G;
    this.#follow = this.#stage.follow = undefined;
    await this.#open(OPENING, "platform", "open");
    // The conversation has just been: the visitor comes in after it.
    if (at) await this.run.runTo(at);
    this.onPlace(undefined);
  }
  async shared(fragment: string) {
    const s = await decode(fragment);
    this.#experiment = playing(s.id);
    this.#follow = s.actions.flatMap((a) => (a.op === "send" || a.op === "send_file" ? [a.id] : [])).at(-1);
    this.#device = s.world.startsWith("crowd") ? "traveller-0.phone" : "lia.phone";
    this.#chat = s.world.startsWith("crowd") ? "rush-hour" : s.world.includes("six") || s.world === "new-laptop" ? G : s.world === "notice-board" ? s.world : "mara";
    if (s.world === "linked-pair") this.#device = "noa.phone";
    await this.#open(s, "platform", "all");
    this.run.play();
  }
  async #open(s: Scenario, journey: JourneyId, aim: string) {
    this.run.pause();
    this.#resume = false;
    this.#picked = undefined;
    this.#texts.clear();
    this.#take(undefined);
    if (this.#set !== journey) {
      this.#set = journey;
      this.#stage.use(SETS[journey]());
      this.node.dataset.set = journey;
    }
    this.#opened = s;
    this.run.speed = Number(this.#speed.value) as Speed;
    await this.run.open(s);
    this.node.dataset.crowd = String((this.#s?.devices.length ?? 0) > 12);
    this.#crowd.node.hidden = this.node.dataset.crowd !== "true";
    this.#stage.select(this.#device);
    this.#look(this.node.dataset.crowd === "true" ? "all" : aim);
    this.#peopleRow();
    this.#draw();
  }
  #opened: Scenario = OPENING;

  async restart() {
    if (this.run.events.length > 2) this.#keepEnding("Last time");
    forgetDrafts();
    forgetAnswers();
    const kept = this.#before;
    if (this.#experiment) await this.play(this.#experiment.id, this.#opened.id);
    else {
      await this.opening();
      this.run.play();
    }
    this.#before = kept;
    this.#draw();
  }
  async reseed() {
    const seed = String(crypto.getRandomValues(new Uint32Array(1))[0]);
    const s = await this.run.replay();
    this.#keepEnding(`Dice ${this.#opened.seed}`);
    await this.#open({ ...this.#opened, ...s, seed, id: this.#opened.id }, this.#set ?? "platform", personOf(this.#device));
    this.#tell(`The same story with other delays: dice ${seed}.`);
    this.run.play();
  }
  /** From here on something else may happen. What was, stays beside it to compare. */
  async branch() {
    const at = this.run.now;
    if (this.run.end > at + 1) {
      await this.run.runTo(this.run.end);
      this.#keepEnding("Before");
      await this.run.backToTime(at);
    } else this.#keepEnding("Before");
    this.run.pause();
    this.#tell("This is a branch now. Do something else and compare the two in Story.");
    this.tab("story");
  }
  async share() {
    const { scenario, left } = withoutWords(await this.run.replay());
    try {
      const link = `${location.origin}/sim/#${await encode(scenario)}`;
      const note = left ? ` ${plural(left, "text")} you typed ${left === 1 ? "is" : "are"} not in it.` : "";
      await navigator.clipboard.writeText(link).then(() => this.#tell(`Link copied. It holds the seed and what was done.${note}`), () => {
        fill(this.#toast, "Copy this link: ", h("input", { readonly: true, value: link, "aria-label": "Link to this run", onfocus: (e: FocusEvent) => (e.target as HTMLInputElement).select() }), note);
        this.#toast.hidden = false;
      });
    } catch (e) {
      this.#tell(`No link: ${e instanceof Error ? e.message : "something went wrong"}.`);
    }
  }
  async save() {
    const { scenario } = withoutWords(await this.run.replay());
    const report = await this.run.judge();
    const body = { kind: "songbird-run-summary", source: __BUILD__, engine: this.#caps?.engine, scenario, events: this.run.events.length, virtual_ms: Math.round(this.run.now), message: this.#s ? facts(this.#s, this.run.events, this.#follow) : {}, checks: report, note: "Simulated in a browser. It says nothing about messages you sent anywhere else." };
    const url = URL.createObjectURL(new Blob([JSON.stringify(body, null, 2)], { type: "application/json" }));
    h("a", { href: url, download: "songbird-run.json" }).click();
    setTimeout(() => URL.revokeObjectURL(url), 5_000);
  }

  /** On a phone the inspector is a sheet of three heights. */
  #sheet() {
    const next = { peek: "half", half: "full", full: "peek" } as const;
    this.node.dataset.sheet = next[(this.node.dataset.sheet as "peek") ?? "peek"];
    this.#look(personOf(this.#device));
  }

  setMode(m: "hero" | "full") {
    this.#mode = m;
    this.node.dataset.mode = m;
    document.documentElement.dataset.view = m;
    this.node.dataset.sheet ??= "peek";
    if (m === "full" || !this.#slot) this.#foot.append(this.#steps);
    else this.#slot.append(this.#steps);
    if (this.#set) this.#look(m === "full" ? personOf(this.#device) : "open");
    if (m === "full") this.#ask(true);
    this.onMode(m);
    this.#draw();
  }
  get mode() {
    return this.#mode;
  }
  /** Reading and drawing are slow to begin: the page asks for them when it has time. */
  async warm() {
    this.#caps = await this.run.capabilities();
  }

  /** If the visitor does nothing, the story is shown to them once. */
  demo(after = 7_000) {
    clearTimeout(this.#demo);
    this.#demo = window.setTimeout(async () => {
      if (this.#touched || !this.#seen || document.hidden || this.#mode !== "hero") return;
      const step = async (c: Command, wait: number) => {
        if (this.#touched) return true;
        await this.run.give(c);
        if (c.op === "send") this.#followIt(c.id);
        await new Promise((ok) => setTimeout(ok, wait));
        return this.#touched;
      };
      if (await step({ op: "disconnect", device: "lia.phone" }, 3_200)) return;
      if (await step({ op: "send", from: "mara.phone", to: G, fixture: "platform-4", id: "moved" }, 5_200)) return;
      if (await step({ op: "reconnect", device: "lia.phone" }, 5_000)) return;
      await step({ op: "send", from: "lia.phone", to: G, fixture: "see-you", id: "see" }, 100);
      this.#draw();
    }, after);
  }

  // ------------------------------------------------------------------ what to do next

  #next(): Step[] {
    const s = this.#s;
    if (!s) return [];
    const go = (c: Command | Command[], then?: () => void) => () => void this.give(c).then((ok) => ok && then?.());
    const dev = (a: string) => s.devices.find((d) => d.alias === a);
    const ringing = s.devices.find((d) => d.call?.phase === "incoming");
    const talking = s.devices.filter((d) => d.call?.phase === "connected");
    if (this.#crowded()) return [{ name: this.run.playing ? "Pause" : "Play", act: () => this.toggle(), main: true }, { name: "Play it again", act: () => void this.restart() }];
    if (ringing || talking.length) {
      const out: Step[] = [];
      if (ringing) out.push({ name: `Answer on ${deviceName(ringing.alias)}`, main: true, act: () => { this.select(ringing.alias); void this.give({ op: "answer", device: ringing.alias }); } });
      const lost = talking.find((d) => d.call?.reconnecting) ?? s.devices.find((d) => d.call && !d.signal);
      if (lost) out.push({ name: `Bring ${deviceName(lost.alias)} back`, main: !ringing, act: go({ op: "reconnect", device: lost.alias }) });
      else if (talking.length > 1) {
        const one = talking.find((d) => d.person === "lia") ?? talking[1]!;
        out.push({ name: `Cut ${deviceName(one.alias)}’s signal`, main: !ringing, act: go({ op: "disconnect", device: one.alias }, () => this.select(one.alias)) });
      }
      const other = s.devices.find((d) => d.elsewhere && d.app === "running" && d.signal);
      if (other) out.push({ name: `Switch to ${deviceName(other.alias)}`, act: go({ op: "switch_here", device: other.alias }, () => this.select(other.alias)) });
      if (talking.length) out.push({ name: "Hang up", act: go(talking.map((d) => ({ op: "hang_up", device: d.alias }) as const)) });
      return out;
    }
    const held = s.devices.find((d) => d.held.length);
    if (held) return [{ name: "Send to everyone", main: true, act: go({ op: "review", device: held.alias, id: held.held[0]!, send: true }) }, { name: "Don’t send", act: go({ op: "review", device: held.alias, id: held.held[0]!, send: false }) }];
    const x = this.#experiment;
    if (x && this.run.scripted) return [{ name: this.run.playing ? "Pause" : "Play", act: () => this.toggle(), main: true }, { name: "One event on", act: () => void this.run.step() }];
    const lia = dev("lia.phone"), group = lia?.groups[G];
    const moved = s.devices.flatMap((d) => d.messages).find((m) => m.fixture === "platform-4");
    const ends: Step[] = [{ name: "See what the service saw", act: () => this.tab("privacy") }, { name: "Try a group call", act: () => void this.play("group-video") }, { name: "Change the ending", act: () => void this.change() }, { name: "Replay this run", act: () => void this.replay() }];
    if (x) return [{ name: "Play it again", main: true, act: () => void this.restart() }, ...(x.variants?.filter((v) => v.scenario !== this.#opened.id).slice(0, 1).map((v) => ({ name: v.name, act: () => void this.play(x.id, v.scenario) })) ?? []), { name: "Change the ending", act: () => void this.change() }, { name: "Next experiment", act: () => void this.play((EXPERIMENTS[(EXPERIMENTS.indexOf(x) + 1) % EXPERIMENTS.length] as Experiment).id) }];
    const away = s.devices.find((d) => d.linked && !d.signal);
    if (!group || !lia) return away ? [{ name: `Bring ${deviceName(away.alias)} back`, main: true, act: go({ op: "reconnect", device: away.alias }) }] : ends.slice(0, 1);
    if (!moved) {
      const id = fresh(s);
      const send: Step = { name: "Send “They moved us to platform 4.”", main: !lia.signal, act: go({ op: "send", from: "mara.phone", to: G, fixture: "platform-4", id }) };
      if (lia.signal) return [{ name: "Take Lia offline", main: true, act: go({ op: "disconnect", device: "lia.phone" }, () => this.select("lia.phone", false)) }];
      const armed = s.faults.some((f) => f.device === "mara.phone" && f.hook === "before_send_reply");
      return [send, ...(armed ? [] : [{ name: "Also lose Mara’s confirmation", act: go({ op: "arm", hook: "before_send_reply", device: "mara.phone", times: 1, effect: "drop" }, () => this.#tell("The answer to Mara’s next message will get lost.")) }])];
    }
    if (!lia.signal) return [{ name: "Bring Lia back", main: true, act: go({ op: "reconnect", device: "lia.phone" }, () => this.select("lia.phone", false)) }, { name: "Look at Mara’s phone", act: () => this.select("mara.phone", false) }, { name: "What waits for Lia?", act: () => this.tab("device") }];
    if (away) return [{ name: `Bring ${deviceName(away.alias)} back`, main: true, act: go({ op: "reconnect", device: away.alias }) }, ...ends.slice(0, 1)];
    const here = lia.messages.find((m) => m.id === moved.id);
    if (!here) return ends;
    if (!here.read) return [{ name: "Let Lia open the chat", main: true, act: go({ op: "open", device: "lia.phone", chat: G }, () => this.select("lia.phone", false)) }, ...ends.slice(0, 2)];
    if (!lia.messages.some((m) => m.fixture === "see-you")) return [{ name: "Reply “I see you!”", main: true, act: go({ op: "send", from: "lia.phone", to: G, fixture: "see-you", id: fresh(s) }, () => this.select("lia.phone", false)) }, ...ends.slice(0, 2)];
    return ends;
  }
  /** Back to the start with everything that was done still in it. */
  async replay() {
    this.#touch();
    await this.run.backToTime(0);
    this.run.play();
  }
  /** To just before the first thing that went wrong, or the last command. */
  async change() {
    this.#touch();
    const e = this.run.events;
    const at = e.find((x) => x.kind === "route_down" || x.kind === "hook_armed" || x.kind === "suspended" || x.kind === "crashed") ?? e.filter((x) => x.kind === "command").at(-1);
    this.#keepEnding("Before");
    if (at) await this.run.backToTime(Math.max(0, at.t - 1));
    this.run.pause();
    this.#tell("Here everything can still turn out differently. Do something else, or press play for the same again.");
    if (this.#mode === "full") this.tab("story");
  }

  // ------------------------------------------------------------------ drawing

  #crowded() {
    return this.node.dataset.crowd === "true";
  }
  #tellTimer = 0;
  #tell(text: string, ms = 5_200) {
    clearTimeout(this.#tellTimer);
    this.#toast.textContent = text;
    this.#toast.hidden = false;
    this.#tellTimer = window.setTimeout(() => (this.#toast.hidden = true), ms);
  }
  /** Once per frame, however many facts came. */
  #draw() {
    if (this.#dirty) return;
    this.#dirty = true;
    const go = () => {
      if (!this.#dirty) return;
      this.#dirty = false;
      this.#paint();
    };
    // A hidden page has no frames, but its facts still want to be right.
    if (document.hidden) setTimeout(go, 0);
    else requestAnimationFrame(go);
  }
  #paint() {
    const s = this.#s;
    if (!s) return;
    if (!s.devices.some((d) => d.alias === this.#device)) this.#device = s.devices[0]?.alias ?? "";
    const chats = s.devices.find((d) => d.alias === this.#device);
    if (this.#chat && !isGroup(this.#chat) && this.#chat === personOf(this.#device)) this.#chat = Object.keys(chats?.groups ?? {})[0] ?? null;
    if (this.#chat && isGroup(this.#chat) && chats && !chats.groups[this.#chat]) this.#chat = null;
    this.#screen.update(s, this.#device, this.#chat);
    this.#frame();
    this.#peopleRow();
    if (this.#crowded()) this.#crowd.draw(s, this.#device);
    const text = this.#crowded() ? this.#crowd.say(s, this.run.events) : now(s, this.run.events, this.#follow);
    say(this.#caption, text);
    this.#stage.describe(`${this.#set === "tunnel" ? "A hillside cut open, with a train in its tunnel" : this.#set === "evening" ? "A station on a rainy evening" : "A railway station in the late afternoon"}. ${text}`);
    const off = s.devices.filter((d) => d.linked && !d.signal).length + Object.values(s.services).filter((v) => v === false).length + s.faults.length + s.devices.filter((d) => d.stalled).length;
    this.#faults.hidden = off === 0 || this.#mode === "hero";
    say(this.#faults, plural(off, "fault"));
    const steps = this.#next();
    const sign = steps.map((x) => `${x.name}${x.main}`).join("|");
    if (this.#steps.dataset.sign !== sign) {
      const had = this.#steps.contains(document.activeElement);
      this.#steps.dataset.sign = sign;
      fill(this.#steps, ...steps.map((x) => h("button", { type: "button", class: `btn${x.main ? " primary" : ""}`, onclick: () => { this.#touch(); x.act(); } }, x.name)));
      if (had) this.#steps.querySelector<HTMLElement>("button")?.focus();
    }
    say(this.#title, this.#experiment?.title ?? "Your run");
    if (this.#mode === "full") {
      this.#ask(false);
      this.#inspector.draw({ s, events: this.run.events, device: this.#device, follow: this.#follow, picked: this.#picked, experiment: this.#experiment, scenario: this.#opened.id, before: this.#before, report: this.#report, service: this.#service, caps: this.#caps, digest: this.#digest });
    }
    this.#time(this.run.now);
    this.#mark();
  }

  /** Checks and the service's own view cost more: a few times a second at most, and on a change. */
  #ask(force: boolean) {
    const t = this.#inspector?.tab;
    if (this.#mode !== "full" || (t !== "evidence" && t !== "privacy")) return;
    const at = performance.now();
    if (!force && at - this.#asked < 400) {
      clearTimeout(this.#later);
      this.#later = window.setTimeout(() => this.#ask(true), 420);
      return;
    }
    this.#asked = at;
    if (t === "privacy") void this.run.serviceView().then((v) => { this.#service = v; this.#draw(); });
    else void Promise.all([this.run.judge(), this.run.digest(), this.#caps ?? this.run.capabilities()]).then(([r, d, c]) => { this.#report = r; this.#digest = d; this.#caps = c; this.#draw(); });
  }
  #later = 0;

  #peopleRow() {
    const s = this.#s;
    if (!s || this.#crowded()) return this.#people.replaceChildren();
    const devices = DEVICES.filter((d) => s.devices.some((x) => x.alias === d));
    const sign = `${devices.join()}|${this.#device}|${s.devices.map((d) => `${d.signal}${d.app}${d.linked}${behind(d) > 0}`).join()}`;
    if (this.#people.dataset.sign === sign) return;
    this.#people.dataset.sign = sign;
    const had = this.#people.contains(document.activeElement);
    const who = personOf(this.#device);
    const people = [...new Set(devices.map(personOf))];
    const state = (d: string) => { const x = s.devices.find((y) => y.alias === d); return !x?.linked ? "none" : x.app !== "running" ? "away" : x.signal ? "ok" : "off"; };
    fill(this.#people, h("div", { class: "pp-who" }, ...people.map((p) => h("button", { type: "button", "aria-pressed": String(p === who), data: { state: state(`${p}.phone`) }, onclick: () => this.#target(p === who ? this.#device : `${p}.phone`) }, nameOf(p))), h("button", { type: "button", class: "pp-all", title: "See everyone", "aria-label": "See everyone", onclick: () => this.#look("all") }, icon("expand", 17))),
      h("div", { class: "pp-dev" }, ...devices.filter((d) => personOf(d) === who).map((d) => h("button", { type: "button", "aria-pressed": String(d === this.#device), data: { state: state(d) }, onclick: () => this.#target(d) }, icon(d.endsWith("phone") ? "phoneish" : "laptop", 17), h("span", {}, deviceName(d).split("’s ")[1] ?? "")))));
    if (had) this.#people.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus();
  }

  #time(t: number) {
    const end = Math.max(this.run.end, 1_000);
    if (this.#range.max !== String(Math.ceil(end))) {
      this.#range.max = String(Math.ceil(end));
      this.#mark();
    }
    if (document.activeElement !== this.#range || this.run.playing) this.#range.value = String(Math.round(t));
    say(this.#clock, t < 3_600_000 ? `${Math.floor(t / 60_000)}:${((t % 60_000) / 1000).toFixed(1).padStart(4, "0")}` : span(t));
  }
  #counted = 0;
  #marked = "";
  #mark() {
    if (this.#mode !== "full") return;
    const end = Number(this.#range.max), n = this.run.events.length;
    const sign = `${Math.round(end / 250)}|${n}|${this.#picked}`;
    if (sign === this.#marked) return;
    this.#marked = sign;
    const some = this.run.events.filter((e) => MARKS[e.kind] || e.id === this.#picked).slice(-240);
    this.#marks.replaceChildren(...some.map((e) => h("i", { class: `${MARKS[e.kind] ?? ""}${e.id === this.#picked ? " picked" : ""}`, style: `left:${((e.t / end) * 100).toFixed(2)}%` })));
  }

  get steps() {
    return this.#steps;
  }
  get title() {
    return this.#title;
  }
  get inspector() {
    return this.#inspector;
  }
  get state() {
    return { s: this.#s, device: this.#device, follow: this.#follow, events: this.run.events as SimEvent[] };
  }
  close() {
    this.run.close();
    this.#stage.close();
  }
}
