// Everything about the run that the picture doesn't say by itself, in six parts. Each part shows
// what the engine observed, and offers the same commands as the tools.
import type { Capabilities, Command, Report, ServiceView, SimEvent, Snapshot } from "../engine/types";
import { STATUS, isGroup, tick } from "../app/screen";
import { chatName, deviceName, nameOf, personOf, words } from "../story/cast";
import { NATIVE } from "../story/native";
import evidence from "../evidence.json";
import type { Experiment } from "../story/experiments";
import { SERVICES, behind, count, line, own } from "../story/tell";
import { fill, h, icon, keep, list, plural, span } from "./dom";
import { TOOLS, linkOf } from "./tools";

const published: { id: string; date: string; suites: { suite: string; passed: number; failed: number; skipped: number }[] } = evidence;

export type Tab = "story" | "device" | "world" | "trace" | "privacy" | "evidence";
export const TABS: [Tab, string][] = [["story", "Story"], ["device", "Device"], ["world", "World"], ["trace", "Trace"], ["privacy", "Privacy"], ["evidence", "Evidence"]];

type Side = "sender" | "service" | "recipient" | "other" | "relay";

export interface Before {
  title: string;
  rows: Record<string, string>;
}
export interface View {
  s: Snapshot;
  events: SimEvent[];
  device: string;
  follow: string | undefined;
  picked: number | undefined;
  experiment: Experiment | undefined;
  scenario: string;
  before: Before | undefined;
  report: Report | undefined;
  service: ServiceView | undefined;
  caps: Capabilities | undefined;
  digest: string;
}
export interface Acts {
  give(c: Command | Command[]): void;
  device(alias: string): void;
  follow(id: string | undefined): void;
  pick(event: number): void;
  goto(event: number): void;
  play(experiment: string, scenario: string): void;
  heal(): void;
  tab(t: Tab): void;
}

/** What is so about the followed message and the run: the rows two branches are compared by. */
export function facts(s: Snapshot, events: SimEvent[], follow: string | undefined): Record<string, string> {
  const rows: Record<string, string> = {};
  const f = follow ? own(s, follow) : undefined;
  if (follow && f) {
    const c = count(events, follow);
    rows[`${nameOf(f.d.person)}’s status`] = f.m.status ? STATUS[f.m.status] : "—";
    rows["Times sent"] = String(c.attempts);
    rows["Times stored"] = String(c.stored);
    if (c.offers) rows["Times handed over"] = String(c.offers);
    const copies = [...c.copies].filter(([d]) => personOf(d) !== f.d.person);
    rows["Devices that show it"] = String(copies.length);
    rows["Most bubbles on one device"] = String(Math.max(0, ...copies.map(([, n]) => n)));
    if (c.dropped) rows["Copies dropped"] = String(c.dropped);
    const last = Math.max(...events.filter((e) => e.kind === "shown" && e.item === follow).map((e) => e.t));
    const first = events.find((e) => e.kind === "submitted" && e.item === follow)?.t;
    if (copies.length && first !== undefined) rows["Until the last device had it"] = span(last - first);
  }
  rows["Still waiting"] = String(s.devices.reduce((n, d) => n + behind(d), 0));
  return rows;
}

const section = (title: string, ...kids: (Node | string | null | false | undefined)[]) => h("section", { class: "in-part" }, h("h3", {}, title), ...kids);
const table = (rows: Record<string, string>) => h("dl", { class: "in-facts" }, ...Object.entries(rows).map(([k, v]) => h("div", {}, h("dt", {}, k), h("dd", {}, v))));

export class Inspector {
  readonly node: HTMLElement;
  #tabs = h("div", { class: "in-tabs", role: "tablist", "aria-label": "About this run" });
  #pane = h("div", { class: "in-pane", role: "tabpanel", tabindex: 0 });
  #acts: Acts;
  #tab: Tab = "story";
  #sign = "";
  #filter = "important";
  #projection: Side = "service";

  constructor(acts: Acts) {
    this.#acts = acts;
    for (const [id, name] of TABS) {
      const b = h("button", { type: "button", role: "tab", id: `tab-${id}`, data: { tab: id }, onclick: () => acts.tab(id) }, name);
      this.#tabs.append(b);
    }
    this.#tabs.addEventListener("keydown", (e) => {
      const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
      if (!step) return;
      e.preventDefault();
      e.stopPropagation();
      const i = (TABS.findIndex(([t]) => t === this.#tab) + step + TABS.length) % TABS.length;
      acts.tab(TABS[i]![0]);
      this.#tabs.querySelector<HTMLElement>(`#tab-${TABS[i]![0]}`)?.focus();
    });
    this.node = h("aside", { class: "insp", "aria-label": "Inspector" }, this.#tabs, this.#pane);
    this.show("story");
  }
  get tab() {
    return this.#tab;
  }
  show(t: Tab) {
    this.#tab = t;
    this.#sign = "";
    for (const b of this.#tabs.children) {
      const on = (b as HTMLElement).dataset.tab === t;
      b.setAttribute("aria-selected", String(on));
      (b as HTMLElement).tabIndex = on ? 0 : -1;
      if (on) b.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
    this.#pane.setAttribute("aria-labelledby", `tab-${t}`);
    this.#pane.scrollTop = 0;
  }

  draw(v: View) {
    if (this.#tab === "trace") return this.#trace(v);
    const kids = this.#of(v);
    const sign = kids.map((k) => k.outerHTML).join("");
    if (sign === this.#sign) return;
    // The control in use stays in use.
    const active = this.#pane.contains(document.activeElement) ? (document.activeElement as HTMLElement).dataset.k : undefined;
    if (active && (document.activeElement as HTMLInputElement).type === "range" && this.#pane.matches(":active")) return;
    this.#sign = sign;
    const top = this.#pane.scrollTop;
    fill(this.#pane, ...kids);
    this.#pane.scrollTop = top;
    if (active) this.#pane.querySelector<HTMLElement>(`[data-k="${active}"]`)?.focus();
  }
  #of(v: View): HTMLElement[] {
    switch (this.#tab) {
      case "story": return this.#story(v);
      case "device": return this.#device(v);
      case "world": return this.#world(v);
      case "privacy": return this.#privacy(v);
      default: return this.#evidence(v);
    }
  }
  #button(name: string, act: () => void, o: { k?: string; quiet?: boolean; off?: boolean; i?: string; on?: boolean } = {}) {
    return h("button", { type: "button", class: `btn small${o.quiet ? " quiet" : ""}`, disabled: o.off, "aria-pressed": o.on === undefined ? undefined : String(o.on), data: { k: o.k ?? name }, onclick: act }, o.i ? icon(o.i, 16) : null, name);
  }

  // ------------------------------------------------------------------ story

  #story(v: View): HTMLElement[] {
    const x = v.experiment;
    const out: HTMLElement[] = [];
    if (x) {
      out.push(h("section", { class: "in-part" }, h("h3", { class: "in-big" }, x.title), h("p", { class: "in-lead" }, x.question), h("p", {}, x.setup),
        x.variants ? h("div", { class: "in-row" }, ...x.variants.map((y) => this.#button(y.name, () => this.#acts.play(x.id, y.scenario), { on: y.scenario === v.scenario, quiet: true }))) : null,
        h("h4", {}, "Look for"), h("ul", { class: "in-list" }, ...x.watch.map((w) => h("li", {}, w)))));
    } else out.push(h("section", { class: "in-part" }, h("h3", { class: "in-big" }, "Your run"), h("p", {}, "Four friends, seven devices, one group. Take a signal away, write from any phone, call someone: nothing here is planned.")));
    const f = v.follow ? own(v.s, v.follow) : undefined;
    const now = facts(v.s, v.events, v.follow);
    if (v.before) {
      const keys = [...new Set([...Object.keys(v.before.rows), ...Object.keys(now)])];
      out.push(section("Two endings", h("table", { class: "in-two" }, h("thead", {}, h("tr", {}, h("td"), h("th", { scope: "col" }, v.before.title), h("th", { scope: "col" }, "Now"))),
        h("tbody", {}, ...keys.map((k) => h("tr", { class: v.before!.rows[k] !== now[k] ? "differs" : "" }, h("th", { scope: "row" }, k), h("td", {}, v.before!.rows[k] ?? "—"), h("td", {}, now[k] ?? "—")))))));
    }
    if (f) out.push(section("This message", h("p", { class: "in-quote" }, `“${words(f.m.fixture, f.m.id)}”`, h("span", {}, ` ${nameOf(personOf(f.m.author))} to ${chatName(f.m.chat)}`)), v.before ? null : table(now), h("div", { class: "in-row" }, this.#button("What the service saw", () => this.#acts.tab("privacy"), { quiet: true, i: "eye" }), this.#button("Follow no message", () => this.#acts.follow(undefined), { quiet: true }))));
    else {
      const all = new Map<string, { fixture: string; by: string }>();
      for (const d of v.s.devices) for (const m of d.messages) all.set(m.id, { fixture: m.fixture, by: m.author });
      if (all.size) out.push(section("Follow a message", h("div", { class: "in-picks" }, ...[...all].slice(-8).map(([id, m]) => h("button", { type: "button", class: "in-pick", data: { k: id }, onclick: () => this.#acts.follow(id) }, h("b", {}, nameOf(personOf(m.by))), words(m.fixture, id))))));
    }
    return out;
  }

  // ------------------------------------------------------------------ a device

  #device(v: View): HTMLElement[] {
    const d = v.s.devices.find((x) => x.alias === v.device);
    if (!d) return [];
    const give = (c: Command | Command[]) => () => this.#acts.give(c);
    const theirs = v.s.devices.filter((x) => x.person === d.person);
    const state: Record<string, string> = {
      Signal: d.signal ? "Yes" : "No", Connection: d.connected ? "Connected" : "None",
      App: !d.linked ? "Signed out" : d.pass ? "Awake for a moment" : d.behind ? "Behind other windows" : { running: "Open", suspended: "Put away", stopped: "Closed" }[d.app],
      "Waits here to be sent": String(d.outbox.length), "Waits for it at the service": String(d.waiting_total),
    };
    for (const [g, x] of Object.entries(d.groups)) state[`${chatName(g)}: still to read`] = x.member ? String(x.behind) : "Not a member";
    const slider = (name: string, key: "latency_ms" | "jitter_ms" | "loss_percent", max: number, unit: string) => {
      const input = h("input", { type: "range", min: 0, max, step: max > 100 ? 10 : 1, value: d.link[key], data: { k: key }, "aria-label": name, "aria-valuetext": `${d.link[key]} ${unit}` });
      const shown = h("output", {}, `${d.link[key]} ${unit}`);
      input.addEventListener("input", () => (shown.textContent = `${input.value} ${unit}`));
      input.addEventListener("change", () => this.#acts.give(linkOf(d, { [key]: Number(input.value) })));
      return h("label", { class: "in-slide" }, h("span", {}, name), shown, input);
    };
    const rate = (name: string, kbps: number, note: Partial<{ latency_ms: number; jitter_ms: number; loss_percent: number }>) => this.#button(name, give(linkOf(d, { kbps, ...note })), { quiet: true, on: d.link.kbps === kbps });
    const main = v.s.devices.find((x) => x.alias === `${d.person}.phone`);
    const tools = TOOLS.map((t) => ({ t, c: t.choices(v.s, d) }));
    return [
      h("section", { class: "in-part" }, h("h3", { class: "in-big" }, deviceName(d.alias)),
        theirs.length > 1 ? h("div", { class: "in-row" }, ...theirs.map((x) => this.#button(deviceName(x.alias).split("’s ")[1] ?? "", () => this.#acts.device(x.alias), { on: x.alias === d.alias, quiet: true }))) : null, table(state)),
      d.linked ? section("Do something to it", ...tools.map(({ t, c }) => h("div", { class: "in-tool" }, h("span", { class: "in-tool-name" }, t.name), h("div", { class: "in-row" }, ...c.map((x) => this.#button(x.name, give(x.commands), { quiet: true, k: `${t.id}-${x.name}` }))))),
        h("div", { class: "in-row" }, this.#button(d.stalled ? "Let it listen again" : "Stop it listening", give({ op: "stall", device: d.alias, on: !d.stalled }), { quiet: true, off: d.app !== "running" }))) : section("Do something to it", h("p", {}, "It isn’t linked to an account.")),
      d.linked ? section("Its connection", h("div", { class: "in-row" }, rate("Fast", 20_000, { latency_ms: 40, jitter_ms: 15, loss_percent: 0 }), rate("Thin", 6_000, { latency_ms: 180, jitter_ms: 60, loss_percent: 0 }), rate("Bad", 1_200, { latency_ms: 420, jitter_ms: 200, loss_percent: 20 })),
        slider("Delay each way", "latency_ms", 2000, "ms"), slider("Varies by", "jitter_ms", 500, "ms"), slider("Lost requests and offers", "loss_percent", 100, "%"),
        h("p", { class: "in-note" }, "Loss here means that a whole request, answer or offer never arrives, not single packets: those a real connection repeats by itself.")) : h("span"),
      section(`${nameOf(d.person)}’s devices`, h("p", {}, `${nameOf(d.person)}’s phone signs the list of devices. Others write to exactly those.`), h("ul", { class: "in-devs" }, ...theirs.map((x) => h("li", {}, h("span", {}, deviceName(x.alias)),
        x.alias === main?.alias ? h("em", {}, "Signs the list") : x.linked && !x.signal && x.app !== "stopped" && !Object.values(main?.knows[d.person] ?? []).includes(x.alias) ? h("em", {}, "Removed") : x.linked ? this.#button("Remove", give({ op: "revoke", by: `${d.person}.phone`, device: x.alias }), { quiet: true, k: `rm-${x.alias}` }) : this.#button("Link", give({ op: "link_device", by: `${d.person}.phone`, device: x.alias }), { quiet: true, k: `ln-${x.alias}` }))))),
    ];
  }

  // ------------------------------------------------------------------ the world

  #world(v: View): HTMLElement[] {
    const s = v.s;
    const give = (c: Command | Command[]) => () => this.#acts.give(c);
    const people = [...new Set(s.devices.map((d) => d.person))];
    const switchRow = (name: string, on: boolean, act: () => void, note?: string) => h("label", { class: "in-switch" }, h("span", {}, name, note ? h("small", {}, note) : null), h("input", { type: "checkbox", role: "switch", checked: on, data: { k: name }, onchange: act }));
    const group = s.devices.map((d) => Object.keys(d.groups)[0]).find(Boolean);
    const admin = s.devices.find((d) => group && d.groups[group]?.member && d.alias.endsWith(".phone"));
    const inside = new Set(group ? (admin?.groups[group]?.members ?? []) : []);
    const by = group ? `${[...inside][0] ?? "mara"}.phone` : "";
    const fault = (f: Snapshot["faults"][number]) => `${{ before_mailbox_ack_apply: "The next “saved it” from", before_send_reply: "The next “stored it” to", before_store_commit: "The next message stored for", before_router_notice: "The next notice for", before_local_save: "The next save on", after_local_save: "Just after the next save on" }[f.hook]} ${deviceName(f.device)} ${{ drop: "gets lost", drop_and_disconnect: "gets lost, with the connection", crash: "closes the app", duplicate: "comes twice", delay: "is slow", refuse: "is refused" }[f.effect]}`;
    const small = people.length <= 8;
    const off = s.devices.filter((d) => d.linked && !d.signal);
    return [
      section("Faults", s.faults.length || off.length ? h("ul", { class: "in-list" }, ...s.faults.map((f) => h("li", {}, fault(f))), ...(small ? off.map((d) => h("li", {}, `${deviceName(d.alias)} has no signal`)) : off.length ? [h("li", {}, `${plural(off.length, "device")} without a signal`)] : [])) : h("p", {}, "None right now."),
        h("div", { class: "in-row" }, this.#button("Heal everything", () => this.#acts.heal(), { i: "heal" }),
          this.#button("Everyone loses signal", give(s.devices.filter((d) => d.linked && d.signal).map((d) => ({ op: "disconnect", device: d.alias }) as const)), { quiet: true })),
        h("p", { class: "in-note" }, "Healing takes the faults away. What waits still waits, and goes on by itself.")),
      section("Services", ...(["delivery", "store", "objects", "push", "media"] as const).map((k) => switchRow(SERVICES[k] ?? k, s.services[k], give({ op: "service", service: k, up: !s.services[k] }), { delivery: "Connections and sessions", store: "What waits for devices, and group logs", objects: "Photos and files, sealed", push: "Wake-ups for apps that are put away", media: "Sound and pictures of calls" }[k])),
        h("div", { class: "in-row" }, ...[0, 3000, 10_000].map((ms) => this.#button(ms ? `Lists ${ms / 1000} s late` : "Lists at once", give({ op: "directory", lag_ms: ms }), { quiet: true, on: s.services.list_lag_ms === ms })))),
      small ? section("Read receipts", ...people.map((p) => switchRow(nameOf(p), s.read_receipts[p] !== false, give({ op: "read_receipts", person: p, on: s.read_receipts[p] === false }))), h("p", { class: "in-note" }, "Someone who doesn’t share them doesn’t see the others’ either.")) : h("span"),
      group && small ? section(chatName(group), h("ul", { class: "in-devs" }, ...people.map((p) => h("li", {}, h("span", {}, nameOf(p)), by.startsWith(`${p}.`) ? h("em", {}, "Runs the group") : inside.has(p) ? this.#button("Take out", give({ op: "remove", by, group, person: p }), { quiet: true, k: `out-${p}` }) : this.#button("Let in", give({ op: "add", by, group, person: p }), { quiet: true, k: `in-${p}` })))),
        ...s.devices.filter((d) => d.linked && inside.has(d.person) && !d.groups[group]?.member && d.groups[group] === undefined).map((d) => h("div", { class: "in-row" }, this.#button(`Let ${deviceName(d.alias)} read the group`, give({ op: "invite", by: `${d.person}.phone`, group, device: d.alias }), { quiet: true }))),
        h("p", { class: "in-note" }, "Whoever leaves keeps what they had. Whoever joins gets what is written from then on.")) : h("span"),
    ];
  }

  // ------------------------------------------------------------------ what happened

  static readonly #MINOR = new Set(["dialing", "ack_sent", "ack_applied", "drain", "session_open", "session_closed", "replied", "applied", "receipt_sent", "receipt_applied", "epoch_seen", "address_kept", "discarded", "notice_repeat"]);
  /** Of receipts, keys and other small things, only what went wrong or changed the group. */
  static readonly #TELLING = new Set(["request_lost", "offer_lost", "hook_hit", "list_refused", "slot_taken", "rejected", "awaits_keys", "missed", "group_changed"]);
  #trace(v: View) {
    if (this.#sign !== "trace") {
      this.#sign = "trace";
      const pick = h("div", { class: "in-row", role: "group", "aria-label": "Which events" }, ...[["important", "What matters"], ["message", "This message"], ["all", "Everything"]].map(([k, n]) => {
        const b = this.#button(n ?? "", () => { this.#filter = k ?? ""; for (const x of pick.children) x.setAttribute("aria-pressed", String(x === b)); this.#last = undefined; if (this.#view) this.#trace(this.#view); }, { quiet: true, on: this.#filter === k });
        return b;
      }));
      fill(this.#pane, h("section", { class: "in-part" }, h("h3", {}, "What happened"), pick), h("div", { class: "in-one" }), h("ol", { class: "in-events", "aria-label": "Events, newest first" }));
      this.#last = undefined;
    }
    this.#view = v;
    const sign = `${v.events.length}|${v.picked}|${v.follow}|${this.#filter}`;
    if (this.#last === sign) return;
    this.#last = sign;
    const picked = v.picked === undefined ? undefined : v.events[v.picked - 1];
    const cause = new Set(picked?.parents ?? []);
    const some = v.events.filter((e) => this.#filter === "all" || (this.#filter === "message" ? e.item === v.follow || e.item?.startsWith(`${v.follow}:`) : !Inspector.#MINOR.has(e.kind) && !(e.item?.includes(":") && !Inspector.#TELLING.has(e.kind)))).slice(-160).reverse();
    keep(this.#pane.querySelector(".in-events") as HTMLElement, some, (e) => String(e.id), (e) => `${e.id === v.picked}|${cause.has(e.id)}|${line(e)}`,
      (e) => h("li", { class: `${e.id === v.picked ? "picked " : ""}${cause.has(e.id) ? "cause" : ""}` }, h("button", { type: "button", onclick: () => this.#acts.pick(e.id) }, h("time", {}, (e.t / 1000).toFixed(1)), h("span", {}, line(e)))));
    const one = this.#pane.querySelector(".in-one") as HTMLElement;
    fill(one, picked ? h("section", { class: "in-part in-detail" }, h("p", { class: "in-lead" }, line(picked)), table({
      "At": `${(picked.t / 1000).toFixed(3)} s`, "Where": picked.actor.includes(".") ? deviceName(picked.actor) : picked.actor, ...(picked.n ? { "Count": String(picked.n) } : {}), ...(picked.seq ? { "Number": String(picked.seq) } : {}),
      "Event": `${picked.id}, ${picked.kind}`, }),
      picked.parents.length ? h("div", {}, h("h4", {}, "Because"), ...picked.parents.map((p) => v.events[p - 1]).filter((p) => p !== undefined).map((p) => h("button", { type: "button", class: "in-pick", onclick: () => this.#acts.pick(p.id) }, line(p)))) : null,
      h("div", { class: "in-row" }, this.#button("Go to this moment", () => this.#acts.goto(picked.id), { quiet: true }))) : null);
  }
  #last: string | undefined;
  #view: View | undefined;

  // ------------------------------------------------------------------ who sees what

  #privacy(v: View): HTMLElement[] {
    const f = v.follow ? own(v.s, v.follow) : undefined;
    const call = v.s.devices.find((d) => d.call)?.call;
    const names: [Side, string][] = [["sender", "Sender"], ["service", "Service"], ["recipient", "Recipient"], ["other", "Other device"], ...(call ? [["relay", "Call relay"] as [Side, string]] : [])];
    const which = names.some(([k]) => k === this.#projection) ? this.#projection : "service";
    const choose = h("div", { class: "in-row", role: "group", "aria-label": "Whose view" }, ...names.map(([k, n]) => this.#button(n, () => { this.#projection = k; this.#acts.tab("privacy"); }, { quiet: true, on: which === k })));
    const head = h("section", { class: "in-part" }, h("h3", {}, "Who sees what"), choose);
    const teach = (t: string) => h("p", { class: "in-note" }, t);
    if (which === "service") {
      const S = v.service;
      if (!S) return [head, h("p", {}, "Asking the service…")];
      const rows = (title: string, note: string, kids: HTMLElement[], none: string) => section(title, teach(note), kids.length ? h("ul", { class: "in-raw" }, ...kids) : h("p", {}, none));
      const s1 = (t: number) => `${(t / 1000).toFixed(1)} s`;
      return [head, h("p", { class: "in-lead" }, "This is all the delivery service holds right now. It has numbers where you see names."),
        rows("Mailboxes", "Stored until the device confirms, 30 days at most.", S.mailboxes.map((m) => h("li", {}, h("b", {}, `Device ${m.device}`), ` ${plural(m.envelopes.length, "sealed envelope")}: `, m.envelopes.slice(0, 4).map((e) => `no. ${e.seq} since ${s1(e.stored_at)}`).join(", "))), "Empty."),
        rows("Group logs", "Sealed entries in order. No list of members, and not who asks.", S.logs.map((g) => h("li", {}, h("b", {}, `Group ${g.group}`), ` epoch ${g.epoch}, ${plural(g.entries.length, "entry", "entries")}${g.entries.length ? `, the last at ${s1(g.entries.at(-1)!.stored_at)}` : ""}`)), "Empty."),
        rows("Files", "Sealed, and padded so that the length says little. Gone once every device has it.", S.objects.map((o) => h("li", {}, h("b", {}, `File ${o.object}`), ` ${(o.bytes / 1_000_000).toFixed(1)} MB, ${plural(o.due, "device")} still to fetch it`)), "None."),
        rows("Connections", "While they last. A connection also has a network address, which this picture leaves out.", S.sessions.map((x) => h("li", {}, h("b", {}, `Device ${x.device}`), ` sent up to ${x.sent}, confirmed up to ${x.acked}`)), "None."),
        ...(S.rooms.length ? [rows("Calls", "Which room, and how many are in it.", S.rooms.map((r) => h("li", {}, h("b", {}, `Room ${r.room}`), ` ${plural(r.participants, "participant")}`)), "None.")] : []),
        h("p", { class: "in-note" }, "It doesn’t hold words, names, authors, reactions or chat names: the engine’s type for this view has no field for them. It does learn when a device connects and how much traffic there is. ", h("a", { href: "/privacy/" }, "More on that"))];
    }
    if (which === "relay") {
      const r = v.service?.rooms ?? [];
      return [head, h("p", { class: "in-lead" }, "The call relay passes sound and pictures on. They are sealed before they leave a device."), section("What it knows", h("ul", { class: "in-raw" }, ...r.map((x) => h("li", {}, h("b", {}, `Room ${x.room}`), ` ${plural(x.participants, "participant")}, each under a name made for this call`))), h("p", {}, "Also: how much each one sends, and when. That is what a relay needs to pass it on.")), h("p", { class: "in-note" }, "No sound or picture exists in this simulation. The native calls harness measures real sealed frames.")];
    }
    if (!f) return [head, h("p", {}, "Pick a message in the story to see it from each side.")];
    const sender = f.d, me = personOf(f.m.author);
    const receivers = v.s.devices.filter((d) => d.person !== me && d.messages.some((m) => m.id === f.m.id));
    const to = v.s.devices.find((d) => d.alias === v.device && d.person !== me && d.messages.some((m) => m.id === f.m.id)) ?? receivers[0];
    if (which === "sender") return [head, h("p", { class: "in-lead" }, deviceName(sender.alias)), section("It holds", table({ Words: `“${words(f.m.fixture, f.m.id)}”`, To: chatName(f.m.chat), Status: f.m.status ? STATUS[f.m.status] : "—" }), h("dl", { class: "in-facts" }, ...f.m.info.map(([p, r]) => h("div", {}, h("dt", {}, nameOf(p)), h("dd", {}, r ? tick(r as never, 15) : null, r ? (STATUS[r as never] ?? r) : "Not yet"))))), h("p", { class: "in-note" }, "Only the people in the chat tell the sender that they have it. The service doesn’t.")];
    if (which === "recipient") {
      const m = to?.messages.find((x) => x.id === f.m.id);
      return [head, h("p", { class: "in-lead" }, to ? deviceName(to.alias) : "Nobody has it yet."), m ? section("It holds", table({ Words: `“${words(m.fixture, m.id)}”`, From: nameOf(me), Chat: isGroup(m.chat) ? chatName(m.chat) : "Direct", "Here since": `${(m.shown / 1000).toFixed(1)} s`, Opened: m.read ? "Yes" : "Not yet" })) : h("p", {}, "When a device has it, its words are here."), h("p", { class: "in-note" }, "Whoever has read a message can keep it, copy it or show it to someone. No messenger can take that back.")];
    }
    const without = v.s.devices.filter((d) => !d.messages.some((m) => m.id === f.m.id));
    return [head, h("p", { class: "in-lead" }, without.length ? list(without.map((d) => deviceName(d.alias))) : "Every device in this picture has it."), h("p", {}, without.length ? `${without.length === 1 ? "It holds" : "They hold"} nothing of this message: not its words, and not that it exists.` : "Take someone out of the group and write again to see a device that doesn’t."), h("p", { class: "in-note" }, "This picture knows every device at once, which nobody in the real system does. It is one page, so it keeps none of them apart: the real apps do, and native tests check them.")];
  }

  // ------------------------------------------------------------------ evidence

  /** The real programs' test beside this experiment, and the last published result of its suite. */
  #native(x: Experiment | undefined): HTMLElement {
    const n = x && NATIVE[x.id], p = published.suites.find((y) => y.suite === n?.suite);
    const all = h("p", {}, h("a", { href: "/reliability/" }, "Published test results"));
    if (!n) return section("Native tests", h("p", {}, "This experiment has no native test of its own."), all);
    return section("Native tests", h("p", {}, "The real programs are tested over the same ground. That result is not this run: it can’t speak for what you change here."),
      h("p", {}, h("code", {}, `${n.suite} / ${n.test}`)),
      table({ "What it does": n.did, "Where it looks": n.looked, "What shows it could fail": n.control, "What it leaves open": n.open }),
      p ? h("p", {}, p.failed ? `In the last published run ${p.failed} tests of this suite failed. ` : `The last published run of this suite: ${p.passed} passed, ${p.skipped} not run. `, h("a", { href: `/reliability/runs/${published.id}/` }, `Test run of ${published.date}`)) : h("p", {}, "There is no published run of this suite."),
      all);
  }
  #evidence(v: View): HTMLElement[] {
    const r = v.report, c = v.caps;
    const broken = r?.findings ?? [];
    const says = new Map(c?.invariants.map((i) => [i.id, i.says]));
    const checked = r?.checks.filter((x) => x.checked > 0) ?? [];
    const mode = { shared_rust: "Shared Rust", simulated: "Simulated", unavailable: "Not here", recorded: "Recorded" };
    return [
      section("Rules checked in this run", r ? h("p", { class: "in-lead" }, broken.length ? `${plural(broken.length, "rule")} broken: ${broken[0]?.invariant}. Expected ${broken[0]?.expected}, got ${broken[0]?.actual}.` : `${plural(checked.length, "rule")} looked at, none broken so far.`) : h("p", {}, "Checking…"),
        h("p", { class: "in-note" }, "A separate checker reads only what was observed. One run that passes says something about this run, not about every run."),
        h("ul", { class: "in-checks" }, ...(r?.checks ?? []).map((x) => h("li", { class: x.broken ? "bad" : x.checked ? "" : "idle" }, h("span", {}, (says.get(x.invariant) ?? x.invariant).replaceAll("'", "’")), h("em", {}, x.broken ? `${x.broken} broken` : x.checked ? `${x.checked}×` : "didn’t come up"))))),
      section("What’s running", h("p", {}, "The parts marked Shared Rust are the same source files that the apps and services are built from, compiled for your browser."),
        ...(c?.components ?? []).map((x) => h("div", { class: "in-comp" }, h("span", { class: `mode ${x.mode}` }, mode[x.mode]), h("b", {}, x.name), h("p", {}, x.note), x.source ? h("code", {}, x.source) : null)),
        h("p", { class: "in-note" }, `Engine ${c?.engine ?? "—"}, scenario format ${c?.scenario_schema ?? "—"}, source ${__BUILD__}. Trace ${v.digest.slice(0, 12)}.`)),
      this.#native(v.experiment),
    ];
  }
}
