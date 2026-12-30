// The picture: a setting, its people, the wires and what travels on them, seen through a camera.
// It is told what is so and draws that. It gives nothing back but which device was picked.
import type { SimEvent, Snapshot } from "../engine/types";
import { DEVICES, PEOPLE, deviceName, personOf } from "../story/cast";
import { Cues, poseOf } from "./clips";
import { figure, type Figure } from "./people";
import { INK, letter, signalBox, type Box, type Setting } from "./set";
import { clamp, draw, el, g, lerp } from "./svg";

/** A letter is drawn for at least this long: the fact it stands for doesn't wait for it. */
const SEEN = 560;
const CAMERA = 560;

interface Trip {
  device: string;
  up: boolean;
  item: string;
  from: number;
  to?: number;
  lost?: boolean;
  key: number;
}
const small = (item: string) => item.includes(":");

/** Every how many ms the scenery and the people are drawn, from the best to the least. */
const PACE = [[66.7, 41.7], [200, 83.4], [1_000, 125]] as const;

export class Stage {
  readonly node = document.createElement("div");
  onPick: (device: string) => void = () => {};
  /** Follow one message: its letters are bright and the others quiet. */
  follow: string | undefined;

  #svg = el("svg", { class: "stage-svg", role: "img", "aria-label": "" });
  #tags = document.createElement("div");
  #set: Setting | undefined;
  #figures = new Map<string, Figure>();
  #holders = new Map<string, SVGGElement>();
  /** `node` is the wire as drawn; `path` is the whole way a letter takes. */
  #wires = new Map<string, { node: SVGGElement; path: SVGPathElement; length: number }>();
  #letters = g({ class: "letters" });
  #box = draw(signalBox());
  #tagOf = new Map<string, HTMLButtonElement>();
  #cues = new Cues();
  #trips: Trip[] = [];
  #snapshot: Snapshot | undefined;
  #t = 0;
  #camera: Box = [0, 0, 100, 100];
  #move: { from: Box; to: Box; at: number } | undefined;
  #aim: string | Box = "all";
  #selected = "";
  #still: boolean;
  #size: ResizeObserver;
  /** How much of the picture's left, right, lower and upper edge something else covers, in pixels. */
  #cover: [number, number, number, number] = [0, 0, 0, 0];

  constructor(still: boolean) {
    this.#still = still;
    this.node.className = "stage";
    this.#tags.className = "stage-tags";
    this.node.append(this.#svg, this.#tags);
    for (const d of DEVICES) {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "tag";
      b.dataset.device = d;
      b.innerHTML = `<span class="tag-name">${PEOPLE[personOf(d)]?.name}</span><span class="tag-note"></span>`;
      b.addEventListener("click", () => this.onPick(d));
      this.#tagOf.set(d, b);
      this.#tags.append(b);
    }
    this.#size = new ResizeObserver(() => this.#fit());
    this.#size.observe(this.node);
  }

  set still(on: boolean) {
    this.#still = on;
  }

  use(set: Setting) {
    this.#set = set;
    this.#svg.replaceChildren();
    this.#figures.clear();
    this.#holders.clear();
    this.#wires.clear();
    const over: SVGElement[] = [];
    set.layers.forEach((layer, i) => {
      if (layer.far < 0 && over.length === 0) over.push(...this.#between(set));
      this.#svg.append(...(layer.far < 0 ? over.splice(0) : []), layer.node);
      for (const [who, at] of Object.entries(set.places)) {
        if (at.above !== i) continue;
        const f = figure(who);
        const body = g({ transform: `translate(${at.x} ${at.y}) scale(${at.flip ? -at.scale : at.scale} ${at.scale})` }, f.node);
        const holder = g({ "data-person": who });
        if (at.mask) {
          const id = `mask-${set.id}-${who}`;
          const clip = el("clipPath", { id });
          clip.innerHTML = at.mask;
          holder.append(clip, g({ "clip-path": `url(#${id})` }, body));
        } else holder.append(body);
        if (at.front) holder.append(at.front);
        holder.addEventListener("click", () => this.onPick(`${who}.phone`));
        this.#figures.set(who, f);
        this.#holders.set(who, holder);
        this.#svg.append(holder);
      }
    });
    this.#air = this.#pose = -1;
    this.#aimAt(this.#aim, false);
    this.frame(this.#t);
  }

  /** The service, the wires and the letters: over the people, behind what is nearest. */
  #between(set: Setting): SVGElement[] {
    const wires = g({ class: "wires" });
    for (const [who, { wire: d, air }] of Object.entries(set.wires)) {
      const path = el("path", { d: `${d}${air}`, class: "wire-air" });
      const node = g({ class: "wire", "data-wire": who }, el("path", { d, class: "wire-ink" }), el("path", { d, class: "wire-lit" }), path);
      wires.append(node);
      this.#wires.set(who, { node, path, length: 0 });
    }
    const box = g({ transform: `translate(${set.box.x} ${set.box.y})`, class: "signal-box" }, this.#box);
    box.addEventListener("click", () => this.onPick("service"));
    return [wires, box, this.#letters];
  }

  /** New facts. */
  sync(snapshot: Snapshot, events: SimEvent[], reset: boolean) {
    this.#snapshot = snapshot;
    if (reset) {
      this.#cues.reset();
      this.#trips = [];
    }
    this.#cues.add(events);
    const open = new Map(this.#trips.filter((x) => x.to === undefined).map((x) => [x.key, x]));
    const begin = (x: Trip) => {
      this.#trips.push(x);
      open.set(x.key, x);
    };
    for (const e of events) {
      const item = e.item ?? "";
      if (e.kind === "request_sent") begin({ device: e.actor, up: true, item, from: e.t, key: e.id });
      else if (e.kind === "offered" && e.device) begin({ device: e.device, up: false, item, from: e.t, key: e.id });
      else if (e.kind === "applied" && !this.#own(e)) this.#trips.push({ device: e.actor, up: false, item, from: e.t, to: e.t + 1, key: -e.id });
      for (const by of e.parents) {
        const x = open.get(by);
        if (!x) continue;
        if (["stored", "appended", "slot_taken", "rejected", "replayed", "received"].includes(e.kind)) x.to = e.t;
        else if (["request_lost", "offer_lost", "hook_hit"].includes(e.kind)) Object.assign(x, { to: e.t, lost: true });
        if (x.to !== undefined) open.delete(by);
      }
    }
    if (this.#trips.length > 400) this.#trips.splice(0, this.#trips.length - 400);
    this.#facts(snapshot);
    this.#pose = -1;
    if (reset) this.#air = -1;
  }
  #own(e: SimEvent) {
    return this.#trips.some((x) => x.up && x.device === e.actor && x.item === e.item);
  }

  #facts(s: Snapshot) {
    const here = new Set(s.devices.filter((d) => d.linked || d.messages.length > 0).map((d) => d.alias));
    for (const [d, tag] of this.#tagOf) tag.hidden = !here.has(d);
    for (const d of s.devices) {
      const tag = this.#tagOf.get(d.alias);
      const note = tag?.querySelector(".tag-note");
      if (!tag || !note) continue;
      const behind = Object.values(d.groups).reduce((n, x) => n + x.behind, 0) + d.waiting_total;
      const [state, text] = d.app === "stopped" ? ["off", "App closed"] : !d.signal ? ["off", behind ? `No signal · ${behind} to come` : "No signal"]
        : d.app === "suspended" ? ["away", behind ? `App put away · ${behind} to come` : "App put away"]
        : !d.connected ? ["busy", "Connecting"] : d.stalled ? ["away", "Not reading"] : d.behind ? ["away", "Behind other windows"] : d.held.length ? ["held", "Waiting for a decision"]
        : d.outbox.some((x) => !x.includes(":")) ? ["busy", "Sending"] : ["ok", d.alias.split(".")[1] === "phone" ? "" : (d.alias.split(".")[1] ?? "")];
      tag.dataset.state = state;
      note.textContent = text ?? "";
      tag.setAttribute("aria-label", `${deviceName(d.alias)}${text ? `: ${text}` : ""}`);
      const box = this.#svg.querySelector(`[data-laptop="${d.alias}"]`);
      box?.querySelector("[data-light]")?.setAttribute("opacity", d.app === "running" ? "0.35" : "0");
      box?.querySelector("[data-lamp]")?.setAttribute("fill", !d.connected ? "#6B6782" : "#4CD486");
    }
    for (const [who, w] of this.#wires) {
      const theirs = s.devices.filter((d) => d.person === who);
      w.node.classList.toggle("cut", theirs.length > 0 && theirs.every((d) => !d.connected));
      w.node.classList.toggle("thin", theirs.some((d) => !d.connected) && theirs.some((d) => d.connected));
    }
    this.#box.classList.toggle("dark", !s.services.delivery);
    s.devices.slice(0, 7).forEach((d, i) => {
      const hole = this.#box.querySelector(`[data-hole="${i}"]`);
      if (hole) hole.innerHTML = Array.from({ length: Math.min(3, d.waiting_total) }, (_, k) => `<g transform="translate(${k * 3 - 2} ${8 - k * 8}) scale(.86)">${letter()}</g>`).join("");
    });
    const roll = this.#box.querySelector("[data-roll]");
    const entries = Object.values(s.devices[0]?.groups ?? {}).reduce((n, x) => n + x.read_up_to + x.behind, 0);
    if (roll) roll.innerHTML = Array.from({ length: Math.min(9, entries) }, (_, k) => `<path d="M84 ${72 - k * 11}h${46 + ((entries - k) * 37) % 32}" stroke="${k === 0 ? "#4B3FA8" : "#A99CC4"}" stroke-width="5" stroke-linecap="round"/>`).join("");
  }

  /** Draws the moment `t`. */
  frame(t: number) {
    this.#t = t;
    const set = this.#set;
    if (!set) return;
    // People move in 24 drawings a second and the scenery in 15, as if drawn by hand. What
    // travels on the wires, and the camera, move with the screen.
    this.#ease();
    const [slow, step] = PACE[this.#pace]!;
    const air = Math.floor(t / slow) * slow, pose = Math.floor(t / step) * step;
    if (air !== this.#air && (!this.#still || this.#air < 0)) set.tick(this.#still ? 0 : air, this.#snapshot);
    this.#air = air;
    const moved = pose !== this.#pose;
    this.#pose = pose;
    if (moved) for (const [who, f] of this.#figures) {
      const phone = this.#snapshot?.devices.find((d) => d.alias === `${who}.phone`);
      f.pose(poseOf(who, pose, this.#cues, { still: this.#still, offline: this.#cues.offlineSince(`${who}.phone`), away: phone !== undefined && phone.app !== "running" }));
    }
    this.#post(t);
    if (!this.#move) this.#place();
  }
  #air = -1;
  #pose = -1;

  #pace = 0;
  #seen: number[] = [];
  /** On a computer that can't keep up, the scenery is drawn less often, then the people. What the
   *  visitor does, and what the engine says, is never put off for a picture. */
  #ease() {
    const at = performance.now();
    if (this.#still || this.#pace === PACE.length - 1) return;
    // A pause isn't slowness.
    if (this.#seen.length && at - this.#seen.at(-1)! > 1_000) this.#seen = [];
    this.#seen.push(at);
    if (this.#seen.length < 20) return;
    const gaps = this.#seen.slice(1).map((x, i) => x - this.#seen[i]!).sort((a, b) => a - b);
    if (gaps[10]! > 50) this.#pace += 1;
    this.#seen = [];
  }

  #post(t: number) {
    const live = this.#trips.filter((x) => t >= x.from && t < Math.max(x.to ?? Infinity, x.from + SEEN) && (x.to !== undefined || t - x.from < 30_000));
    while (this.#letters.childElementCount > live.length) this.#letters.lastElementChild?.remove();
    while (this.#letters.childElementCount < live.length) this.#letters.append(draw(`<g class="letter">${letter()}</g><circle class="receipt" r="9" fill="#F2C35B" stroke="${INK}" stroke-width="3"/>`));
    live.forEach((x, i) => {
      const node = this.#letters.children[i] as SVGGElement;
      const wire = this.#wires.get(personOf(x.device));
      if (!wire) return;
      wire.length ||= wire.path.getTotalLength();
      const long = Math.max((x.to ?? x.from) - x.from, SEEN);
      let k = x.to === undefined && t - x.from > SEEN * 0.9 ? 0.9 : clamp((t - x.from) / long);
      k = this.#still ? 0.5 : k * k * (3 - 2 * k);
      const fallen = x.lost ? clamp((k - 0.5) * 2) : 0;
      const along = x.up ? 1 - (x.lost ? Math.min(k, 0.55) : k) : x.lost ? Math.min(k, 0.6) : k;
      const p = wire.path.getPointAtLength(along * wire.length);
      const mine = !this.follow || x.item === this.follow || x.item.startsWith(`${this.follow}:`);
      node.setAttribute("transform", `translate(${p.x.toFixed(1)} ${(p.y + fallen * 90).toFixed(1)}) rotate(${(fallen * 40).toFixed(0)})`);
      node.setAttribute("opacity", String((mine ? 1 : 0.3) * (1 - fallen)));
      node.classList.toggle("is-receipt", small(x.item));
    });
  }

  // ---------------------------------------------------------------- the camera

  get aim() {
    return this.#aim;
  }
  look(at: string | Box) {
    this.#aimAt(at, !this.#still);
  }
  select(device: string) {
    this.#selected = device;
    for (const [d, b] of this.#tagOf) b.setAttribute("aria-pressed", String(d === device));
    for (const [who, h] of this.#holders) h.classList.toggle("chosen", who === personOf(device));
  }

  #aimAt(at: string | Box, moving: boolean) {
    this.#aim = at;
    const to = this.#framed(at);
    if (!to) return;
    if (!moving) {
      this.#move = undefined;
      this.#see(to);
      return;
    }
    this.#move = { from: this.#camera, to, at: performance.now() };
    const go = (now: number) => {
      const m = this.#move;
      if (!m || m.to !== to) return;
      const k = clamp((now - m.at) / CAMERA), e = 1 - (1 - k) ** 3;
      this.#see([0, 1, 2, 3].map((i) => lerp(m.from[i]!, m.to[i]!, e)) as Box);
      if (k < 1) requestAnimationFrame(go);
      else this.#move = undefined;
    };
    requestAnimationFrame(go);
  }
  /** Says what covers the picture: what matters is framed between. */
  cover(left: number, right: number, below = 0, above = 0) {
    if ([left, right, below, above].every((v, i) => Math.abs(v - (this.#cover[i] ?? 0)) < 2)) return;
    this.#cover = [left, right, below, above];
    this.#aimAt(this.#aim, !this.#still);
  }
  #fit() {
    this.#aimAt(this.#aim, false);
  }
  /** A frame of the setting grown to the shape of the page's window on it. */
  #framed(at: string | Box): Box | undefined {
    let box = typeof at === "string" ? this.#set?.frames[at] : at;
    const [left, right, below, above] = this.#cover;
    const w = this.node.clientWidth, h = Math.max(120, this.node.clientHeight - below - above);
    // Where there is little room, a person is their face and their hands.
    const who = typeof at === "string" && below ? this.#set?.places[at] : undefined;
    if (who) box = [who.x - 200 * who.scale, who.y - 372 * who.scale, 400 * who.scale, 350 * who.scale];
    if (!box || !w || !h) return undefined;
    let [x, y, bw, bh] = box;
    const free = Math.max(160, w - left - right);
    // Never wider than the setting is drawn: a flat window shows less of its height instead.
    const most = (3_900 * free) / w;
    if ((bh * free) / h > most) {
      const nh = (most * h) / free;
      y += (bh - nh) * 0.5;
      bh = nh;
    }
    if (bw / bh < free / h) {
      const nw = (bh * free) / h;
      x -= (nw - bw) / 2;
      bw = nw;
    } else {
      const nh = (bw * h) / free;
      y -= (nh - bh) * 0.62;
      bh = nh;
    }
    const k = bw / free;
    return [x - left * k, y - above * k, w * k, bh + (below + above) * k];
  }
  #see(c: Box) {
    this.#camera = c;
    this.#svg.setAttribute("viewBox", c.map((v) => v.toFixed(1)).join(" "));
    const set = this.#set;
    if (set) {
      const dx = c[0] + c[2] / 2 - set.size[0] / 2;
      for (const layer of set.layers) if (layer.far) layer.node.setAttribute("transform", `translate(${(dx * layer.far).toFixed(1)} 0)`);
    }
    this.#place();
  }
  /** Where a point of the setting is on the page. */
  where(x: number, y: number): [number, number] {
    const k = this.node.clientWidth / this.#camera[2];
    return [(x - this.#camera[0]) * k, (y - this.#camera[1]) * k];
  }
  phoneAt(who: string): [number, number] | undefined {
    const at = this.#set?.places[who], f = this.#figures.get(who);
    if (!at || !f) return undefined;
    const p = f.phone();
    return this.where(at.x + p.x * at.scale, at.y + p.y * at.scale);
  }
  #place() {
    const set = this.#set;
    if (!set) return;
    const w = this.node.clientWidth, h = this.node.clientHeight;
    for (const [d, tag] of this.#tagOf) {
      const who = personOf(d), at = set.places[who];
      if (!at) continue;
      const other = d.split(".")[1] !== "phone";
      const [x, y] = this.where(at.x + (other ? -190 : 10) * at.scale, at.y + (other ? -30 : -345) * at.scale);
      const seen = x > 30 && x < w - 30 && y > 24 && y < h - 20;
      tag.style.transform = `translate(-50%,-50%) translate(${x.toFixed(1)}px,${y.toFixed(1)}px)`;
      tag.classList.toggle("unseen", !seen);
      tag.tabIndex = seen ? 0 : -1;
    }
    void this.#selected;
  }
  /** Where a device, or the signal box (`service`), is on the page. */
  spot(d: string): [number, number] {
    const set = this.#set;
    if (!set) return [0, 0];
    if (d === "service") return this.where(set.box.x, set.box.y + 60);
    const at = set.places[personOf(d)];
    return at ? this.where(at.x + (d.endsWith(".phone") ? 0 : -170 * at.scale), at.y - 120 * at.scale) : [0, 0];
  }
  describe(text: string) {
    this.#svg.setAttribute("aria-label", text);
  }
  close() {
    this.#size.disconnect();
  }
}
