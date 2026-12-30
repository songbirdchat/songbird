// One device's app, as its person sees it: a real page over the engine's view of that device.
// It shows what is on the device and nothing else, and every control gives the engine a command.
import type { CallView, Command, DeviceView, MessageView, Snapshot, Status, Tile } from "../engine/types";
import { MOST_LETTERS, REPLIES, chatName, deviceName, draft, nameOf, personOf, words } from "../story/cast";
import { ended } from "../story/tell";
import { clock, fill, h, icon, keep, list, plural, say, span } from "../ui/dom";
import { avatar, bust, groupAvatar } from "./faces";

const GROUPS = new Set(["platform-six", "rush-hour", "notice-board"]);
export const isGroup = (chat: string) => GROUPS.has(chat);
const FRIENDS = ["mara", "lia", "sami", "noa"];

export const STATUS: Record<Status, string> = { sending: "Sending", sent: "Sent", delivered: "Delivered", read: "Read", played: "Played", failed: "Not sent" };
const MARK: Record<Status, string> = {
  sending: `<circle cx="12" cy="12" r="8"/><path d="M12 8v4l2.500 1.500"/>`,
  sent: `<path d="M5 12.500 9.500 17 19 7.500"/>`,
  delivered: `<path d="M2 12.500 6.500 17 16 7.500M10 15.500l1.500 1.500L21 7.500"/>`,
  read: `<circle cx="12" cy="12" r="11" fill="currentColor" stroke="none"/><path class="tick-in" d="M4.500 12.500 8 16l7-7.500M10.500 15l1 1 7-7.500"/>`,
  played: `<circle cx="9" cy="12" r="8.500" fill="currentColor" stroke="none"/><path class="tick-in" stroke-width="1.900" d="M3.900 12.400l2.500 2.500 5-5.400M8.200 14.200l.7.7L14 9.500"/><path stroke-width="1.800" d="M19.200 9a3.750 3.750 0 0 1 0 6M22.500 6.600a7.100 7.100 0 0 1 0 10.800"/>`,
  failed: `<path d="M12 3 22 20.500H2zM12 9v4M12 17h.01"/>`,
};
/** The apps' own status marks. */
export function tick(st: Status, size = 16): SVGSVGElement {
  const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const a = { viewBox: "0 0 24 24", width: size, height: size, fill: "none", stroke: "currentColor", "stroke-width": 2.2, "stroke-linecap": "round", "stroke-linejoin": "round", role: "img", "aria-label": STATUS[st] };
  for (const [k, v] of Object.entries(a)) s.setAttribute(k, String(v));
  s.classList.add("tick", `tick-${st}`);
  s.innerHTML = MARK[st];
  return s;
}

/** What a message answers: said by the page, like its words. */
const answers = new Map<string, string>();
export const forgetAnswers = () => answers.clear();
let made = 0;
/** A name for a message of the visitor's, not used in this run yet. */
export const fresh = (s: Snapshot | undefined, what = "v") => {
  let id: string;
  do id = `${what}${++made}`;
  while (s?.devices.some((d) => d.messages.some((m) => m.id === id) || d.calls.some(([c]) => c === id)));
  return id;
};
const PHOTO = `<svg viewBox="0 0 220 150" role="img" aria-label="Photo: a station sign with the number 4"><path fill="#F6C48C" d="M0 0h220v150H0z"/><path fill="#FDE6C0" d="M0 0h220v60C150 40 90 80 0 52z"/><path fill="#8A5E74" d="M0 118h220v32H0z"/><path fill="#E9BE92" d="M0 128h220v22H0z"/><path fill="#6A4B7E" d="M30 0h9v130h-9zM181 0h9v130h-9zM0 14h220v8H0z"/><rect x="62" y="22" width="96" height="78" rx="10" fill="#4B3FA8" stroke="#2B1F4F" stroke-width="4"/><path d="M80 22V8M140 22V8" stroke="#2B1F4F" stroke-width="4"/><text x="110" y="82" font-size="58" font-weight="800" text-anchor="middle" fill="#fff">4</text></svg>`;

export interface Hands {
  give(c: Command): void;
  /** Which chat the screen shows; null is the list. */
  show(chat: string | null): void;
  follow(id: string): void;
}
interface Parts {
  head: HTMLElement;
  bar: HTMLElement;
  log: HTMLElement;
  notice: HTMLElement;
  chips: HTMLElement;
  form: HTMLFormElement;
  field: HTMLInputElement;
  side: HTMLElement | null;
  sheet: HTMLElement;
}
interface ChatRow {
  chat: string;
  last: string;
  at: string;
  when: number;
  unread: number;
}
type Row = { key: string; t: number; m?: MessageView; text?: string };

export class Screen {
  readonly node: HTMLElement;
  /** Reduced motion: faces on a call hold still. */
  still = false;
  #hands: Hands;
  #body = h("div", { class: "ph-body" });
  #time = h("span", { class: "ph-time" });
  #signal = h("span", { class: "ph-signal" });
  #kind = "";
  #device = "";
  #chat: string | null = null;
  #s!: Snapshot;
  #d!: DeviceView;
  #parts: Parts | undefined;
  #sheet: { id: string; mode: "menu" | "edit" } | undefined;
  #reply: string | undefined;
  #typed = new Map<string, string>();
  #tiles = new Map<string, ReturnType<typeof bust>>();
  #at = 0;
  #drawing = -1;

  constructor(hands: Hands) {
    this.#hands = hands;
    this.#signal.innerHTML = "<i></i><i></i><i></i><i></i><b></b>";
    this.node = h("section", { class: "screen" }, h("div", { class: "ph-top" }, this.#time, h("span", { class: "ph-cam" }), this.#signal), this.#body);
  }

  update(s: Snapshot, device: string, chat: string | null) {
    const d = s.devices.find((x) => x.alias === device);
    if (!d) return;
    const moved = device !== this.#device;
    if (moved || chat !== this.#chat) {
      this.#sheet = undefined;
      this.#reply = undefined;
    }
    this.#s = s;
    this.#d = d;
    this.#device = device;
    this.#chat = chat;
    const wide = d.platform === "laptop" || d.platform === "desktop";
    this.node.dataset.os = d.platform;
    this.node.classList.toggle("wide", wide);
    this.node.setAttribute("aria-label", `The screen of ${deviceName(device)}`);
    say(this.#time, clock(s.now));
    this.#signal.dataset.on = String(d.signal);
    const kind = !d.linked ? "unlinked" : d.app === "stopped" ? "off" : d.app === "suspended" && !d.pass ? "lock" : d.call ? "call" : chat === null && !wide ? "list" : "chat";
    if (kind !== this.#kind || moved) {
      this.#kind = kind;
      this.#parts = undefined;
      this.#tiles.clear();
      this.#body.replaceChildren();
      this.#body.dataset.kind = kind;
      this.#body.dataset.sign = "";
    }
    if (kind === "chat") this.#chatView(wide);
    else if (kind === "call" && d.call) this.#callView(d.call);
    else this.#plain(kind);
  }
  #again() {
    this.update(this.#s, this.#device, this.#chat);
  }
  /** Whether the picture there is new. */
  #new(sign: string, on: HTMLElement = this.#body) {
    if (on.dataset.sign === sign) return false;
    on.dataset.sign = sign;
    return true;
  }

  /** Between two facts: only what moves with time. */
  frame(t: number) {
    this.#at = t;
    const c = this.#kind === "call" ? this.#d.call : null;
    if (!c) return;
    const timer = this.#body.querySelector("[data-timer]");
    if (timer && c.since !== null) say(timer, `${Math.floor((t - c.since) / 60_000)}:${String(Math.floor((t - c.since) / 1000) % 60).padStart(2, "0")}`);
    const quiet = (id: string) => (id === this.#device ? c.muted : c.tiles.find((y) => y.device === id)?.muted !== false);
    const speakers = [this.#device, ...c.tiles.map((x) => x.device)].filter((x) => !quiet(x));
    const turn = speakers[Math.floor(t / 2_600) % Math.max(1, speakers.length)];
    for (const x of c.tiles) {
      if (x.flowing) continue;
      const n = this.#body.querySelector(`[data-tile="${x.device}"] [data-gone]`);
      if (n) say(n, `Nothing new for ${span(Math.max(0, t - x.since))}`);
    }
    const drawing = Math.floor(t / 41.7);
    if (this.still || drawing === this.#drawing) return;
    this.#drawing = drawing;
    for (const [id, b] of this.#tiles) {
      const live = id === this.#device ? !c.reconnecting : c.tiles.find((x) => x.device === id)?.flowing === true;
      if (!live) continue;
      // Whoever's turn it is speaks; a muted person's mouth stays shut.
      const k = Math.floor(t / 83);
      const word = turn === id ? Math.abs(Math.sin(k * 1.7) * Math.sin(k * 0.53 + 1)) : 0;
      b.pose({ ...b.base, mouth: 0.4, open: word * 0.9, tilt: Math.sin(t / 1_900 + id.length) * 3, brow: 0.3 + word * 0.4, rise: Math.sin(t / 900) * 1.4 });
      b.node.parentElement?.classList.toggle("speaks", word > 0.12);
    }
  }

  // ------------------------------------------------------------------ the plain screens

  #plain(kind: string) {
    const d = this.#d, s = this.#s;
    const who = nameOf(d.person);
    const button = (text: string, c: Command) => h("button", { class: "ph-button", type: "button", onclick: () => this.#hands.give(c) }, text);
    if (kind === "list") {
      const chats = this.#chats();
      if (this.#new(JSON.stringify([chats, d.elsewhere]))) fill(this.#body, h("header", { class: "li-head" }, h("h3", {}, "Chats")), this.#bar(), this.#list(chats, null));
      return;
    }
    const missed = kind === "lock" ? d.messages.filter((m) => !m.read && personOf(m.author) !== d.person) : [];
    if (!this.#new(`${kind}${missed.map((m) => m.id).join()}`)) return;
    if (kind === "off") {
      fill(this.#body, h("div", { class: "ph-dark" }, h("p", {}, "The app is closed."), h("p", { class: "dim" }, "What it had saved is still on the device. The rest waits for it."), button("Start the app", { op: "start", device: d.alias })));
    } else if (kind === "unlinked") {
      const never = d.messages.length === 0 && !s.devices.some((x) => x.alias !== d.alias && x.knows[d.person]?.includes(d.alias));
      fill(this.#body, h("div", { class: "ph-dark light" }, icon("feather", 34), h("h3", {}, "Songbird"),
        h("p", {}, never ? `This device isn’t linked to ${who}’s account.` : `This device is signed out of ${who}’s account.`),
        h("p", { class: "dim" }, never ? `${who} links it from the phone, which signs a new list of devices.` : "What others write doesn’t come here any more."),
        never ? button("Link it from the phone", { op: "link_device", by: `${d.person}.phone`, device: d.alias }) : null));
    } else {
      const note = (m: MessageView) => h("div", { class: "note" }, avatar(personOf(m.author), 30), h("span", {}, h("b", {}, isGroup(m.chat) ? chatName(m.chat) : nameOf(personOf(m.author))), h("span", {}, isGroup(m.chat) ? `${nameOf(personOf(m.author))}: ${words(m.fixture, m.id)}` : words(m.fixture, m.id))));
      fill(this.#body, h("div", { class: "ph-dark lock" }, h("p", { class: "lock-time" }, clock(s.now)), ...missed.slice(-3).map(note), missed.length ? null : h("p", { class: "dim" }, "Nothing new."), button("Open Songbird", { op: "resume", device: d.alias })));
    }
  }

  #chats(): ChatRow[] {
    const d = this.#d;
    const people = [...new Set(this.#s.devices.map((x) => x.person))].filter((p) => p !== d.person);
    return [...Object.keys(d.groups), ...people].slice(0, 12).map((chat) => {
      const m = d.messages.filter((x) => x.chat === chat);
      const last = m.at(-1);
      const by = last && isGroup(chat) ? `${personOf(last.author) === d.person ? "You" : nameOf(personOf(last.author))}: ` : "";
      return { chat, last: last ? by + words(last.fixture, last.id) : "", at: last ? clock(last.shown) : "", when: last?.shown ?? -1, unread: m.filter((x) => !x.read && personOf(x.author) !== d.person).length };
    }).sort((a, b) => b.when - a.when);
  }
  #list(chats: ChatRow[], current: string | null) {
    const row = (c: ChatRow) => h("li", {}, h("button", { type: "button", class: "li-row", "aria-current": String(c.chat === current), onclick: () => this.#hands.show(c.chat) },
      isGroup(c.chat) ? groupAvatar(this.#d.groups[c.chat]?.members ?? [], 44) : avatar(c.chat, 44),
      h("span", { class: "li-text" }, h("b", {}, chatName(c.chat)), h("span", {}, c.last || "No messages yet")),
      h("span", { class: "li-side" }, h("time", {}, c.at), c.unread ? h("em", { "aria-label": `${c.unread} unread` }, c.unread) : null)));
    return h("ul", { class: "li-rows" }, ...chats.map(row));
  }

  /** "On a call on your phone": the way to take it over. */
  #bar(): HTMLElement {
    const d = this.#d;
    if (!d.elsewhere) return h("div", { class: "el-bar", hidden: true });
    const on = deviceName(d.elsewhere[1]).replace(`${nameOf(d.person)}’s`, "your");
    return h("div", { class: "el-bar" }, icon("phone", 18), h("span", {}, `On a call on ${on}`), h("button", { type: "button", onclick: () => this.#hands.give({ op: "switch_here", device: d.alias }) }, "Switch here"));
  }

  // ------------------------------------------------------------------ a chat

  #build(wide: boolean): Parts {
    const field = h("input", { type: "text", maxlength: MOST_LETTERS, placeholder: "Message", autocomplete: "off", "aria-label": "Message", enterkeyhint: "send" });
    const side = (name: string, i: string, cls: string, act: () => void) => h("button", { type: "button", class: `co-side ${cls}`, title: name, "aria-label": name, onclick: act }, icon(i, 22));
    const form = h("form", { class: "co-form", autocomplete: "off" }, side("Send a photo", "photo", "", () => this.#file()), field, side("Send a voice note", "mic", "co-mic", () => this.#send("voice-note")),
      h("button", { type: "submit", class: "co-send", title: "Send", "aria-label": "Send" }, icon("send", 20)));
    field.addEventListener("input", () => {
      this.#typed.set(`${this.#device}/${this.#chat}`, field.value);
      form.classList.toggle("full", field.value.trim() !== "");
    });
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      const text = field.value.trim();
      if (!text) return;
      const edit = this.#sheet?.mode === "edit" ? this.#sheet.id : undefined;
      field.value = "";
      this.#typed.delete(`${this.#device}/${this.#chat}`);
      form.classList.remove("full");
      if (edit) {
        this.#sheet = undefined;
        this.#hands.give({ op: "edit", device: this.#device, id: edit, fixture: draft(text) });
      } else this.#send(draft(text));
    });
    const P: Parts = {
      head: h("header", { class: "ch-head" }), bar: h("div"), notice: h("div", { class: "ch-notice" }), log: h("ol", { class: "ch-log", tabindex: 0, "aria-label": "Messages" }),
      chips: h("div", { class: "co-chips", role: "group", "aria-label": "Quick words" }), form, field, side: wide ? h("nav", { class: "ch-side", "aria-label": "Chats" }) : null, sheet: h("div", { class: "ch-sheet", hidden: true }),
    };
    fill(this.#body, P.side, h("div", { class: "ch-pane" }, P.head, P.bar, P.log, P.notice, h("footer", { class: "co" }, P.chips, form), P.sheet));
    this.#parts = P;
    return P;
  }
  #send(fixture: string) {
    if (!this.#chat) return;
    const id = fresh(this.#s);
    if (this.#reply) answers.set(id, this.#reply);
    this.#reply = undefined;
    this.#hands.give({ op: "send", from: this.#device, to: this.#chat, fixture, id });
  }
  #file() {
    if (this.#chat) this.#hands.give({ op: "send_file", from: this.#device, to: this.#chat, fixture: "platform-sign", id: fresh(this.#s, "p"), bytes: 3_400_000 });
  }

  #chatView(wide: boolean) {
    const d = this.#d;
    const chat = this.#chat ?? this.#chats()[0]?.chat ?? "";
    this.#chat = chat;
    const P = this.#parts ?? this.#build(wide);
    const group = d.groups[chat];
    const typed = `${d.alias}/${chat}`;
    if (P.form.dataset.for !== typed) {
      P.form.dataset.for = typed;
      P.field.value = this.#typed.get(typed) ?? "";
      P.form.classList.toggle("full", P.field.value !== "");
    }
    this.#head(P, chat, wide);
    const bar = this.#bar();
    if (P.bar.outerHTML !== bar.outerHTML) {
      P.bar.replaceWith(bar);
      P.bar = bar;
    }
    if (P.side) {
      const chats = this.#chats();
      if (this.#new(JSON.stringify([chats, chat]), P.side)) fill(P.side, h("h3", {}, "Chats"), this.#list(chats, chat));
    }
    const mine = d.messages.filter((m) => m.chat === chat);
    const over = d.calls.filter(([c], i) => d.calls.findIndex(([x]) => x === c) === i);
    const calls: Row[] = group ? [] : over.slice(0, 3).map(([c, how, t]) => ({ key: `call-${c}`, t, text: how === "missed" ? `Missed call, ${clock(t)}` : `Call: ${ended(how)}, ${clock(t)}` }));
    const rows: Row[] = [...mine.map((m) => ({ key: m.id, t: m.shown, m })), ...calls].sort((a, b) => a.t - b.t);
    const low = P.log.scrollHeight - P.log.scrollTop - P.log.clientHeight < 60;
    const before = P.log.childElementCount;
    keep<Row>(P.log, [{ key: "day", t: -1, text: "Today" }, ...rows], (r) => r.key,
      (r) => (r.m ? JSON.stringify([r.m, d.held.includes(r.key), words(r.m.fixture, r.m.id), this.#lead(mine, r.m)]) : (r.text ?? "")),
      (r) => (r.m ? this.#bubble(r.m, this.#lead(mine, r.m), group !== undefined) : h("li", { class: "ch-day" }, h("span", {}, r.text))));
    this.#notices(P, mine, chat);
    if (low || before !== P.log.childElementCount) P.log.scrollTop = P.log.scrollHeight;
    // Quick words: what this person would say next.
    const out = group !== undefined && (!group.member || group.missing === "certain");
    P.form.hidden = out;
    const said = new Set(mine.map((m) => m.fixture));
    const next = out ? [] : (REPLIES[d.person] ?? ["ok"]).filter((x) => !said.has(x)).slice(0, 3);
    if (this.#new(next.join(), P.chips)) fill(P.chips, ...next.map((x) => h("button", { type: "button", onclick: () => this.#send(x) }, words(x))));
    this.#menu(P, mine);
  }
  #head(P: Parts, chat: string, wide: boolean) {
    const d = this.#d, group = d.groups[chat];
    const busy = d.call !== null || !d.connected || (group ? !group.member || group.missing === "certain" : false);
    const sub = !d.signal ? "No signal" : !d.connected ? "Connecting…" : group ? (group.member ? plural(group.members.length, "member") : "You left this group") : "Direct chat";
    if (!this.#new([chat, sub, busy, group?.members.join(), wide].join("|"), P.head)) return;
    const call = (video: boolean) => h("button", { type: "button", class: "ch-icon", title: video ? "Video call" : "Call", "aria-label": `${video ? "Video call" : "Call"} ${chatName(chat)}`, disabled: busy,
      onclick: () => this.#hands.give({ op: "call", from: d.alias, to: chat, video, id: fresh(this.#s, "c") }) }, icon(video ? "video" : "phone", 21));
    fill(P.head, wide ? null : h("button", { type: "button", class: "ch-icon", "aria-label": "Back to the chats", onclick: () => this.#hands.show(null) }, icon("back", 22)),
      group ? groupAvatar(group.members, 36) : avatar(chat, 36), h("div", { class: "ch-title" }, h("b", {}, chatName(chat)), h("span", {}, sub)), call(false), call(true));
  }
  /** What needs a decision, whether the person has looked, and what is being written. */
  #notices(P: Parts, mine: MessageView[], chat: string) {
    const d = this.#d;
    const held = d.held.find((id) => mine.some((m) => m.id === id));
    const unread = mine.some((m) => !m.read && personOf(m.author) !== d.person) && d.open !== chat;
    const editing = this.#sheet?.mode === "edit";
    const missing = d.groups[chat]?.missing;
    if (!this.#new([held, unread, this.#reply, editing, missing].join("|"), P.notice)) return;
    const review = (send: boolean) => () => held && this.#hands.give({ op: "review", device: d.alias, id: held, send });
    const quote = (text: string, name: string, stop: () => void) => h("div", { class: "nt quote" }, h("span", {}, text), h("button", { type: "button", class: "ch-icon", "aria-label": name, onclick: () => { stop(); this.#again(); } }, icon("close", 16)));
    fill(P.notice,
      missing ? h("div", { class: "nt slim" }, h("span", {}, missing === "certain" ? "Messages are missing here. New ones can’t be read or sent until someone adds this phone to the group again." : "Messages may be missing here: this phone was away for more than 30 days.")) : null,
      held ? h("div", { class: "nt" }, h("p", {}, "The group has changed since you wrote this. Send it to everyone who is in it now?"), h("div", { class: "nt-row" }, h("button", { type: "button", class: "ph-button", onclick: review(true) }, "Send to everyone"), h("button", { type: "button", class: "ph-button quiet", onclick: review(false) }, "Don’t send"))) : null,
      !held && unread ? h("div", { class: "nt slim" }, h("span", {}, `${nameOf(d.person)} hasn’t opened this chat.`), h("button", { type: "button", class: "ph-button", onclick: () => this.#hands.give({ op: "open", device: d.alias, chat }) }, "Open it")) : null,
      this.#reply ? quote(`Replying to “${words(mine.find((m) => m.id === this.#reply)?.fixture ?? "")}”`, "Don’t reply to it", () => (this.#reply = undefined)) : null,
      editing ? quote("Changing your message", "Leave it as it was", () => { this.#sheet = undefined; P.field.value = ""; P.form.classList.remove("full"); }) : null);
  }
  /** The first of a run of messages by one person. */
  #lead(all: MessageView[], m: MessageView) {
    const before = all[all.indexOf(m) - 1];
    return !before || personOf(before.author) !== personOf(m.author);
  }

  #bubble(m: MessageView, lead: boolean, group: boolean) {
    const d = this.#d;
    const by = personOf(m.author), own = by === d.person, held = d.held.includes(m.id);
    const quoted = d.messages.find((x) => x.id === answers.get(m.id));
    const inner = m.file ? this.#photo(m) : m.fixture === "voice-note" ? this.#voice(m, own) : h("span", { class: "b-text" }, words(m.fixture, m.id));
    const more = () => {
      this.#sheet = { id: m.id, mode: "menu" };
      this.#hands.follow(m.id);
      this.#again();
    };
    return h("li", { class: `b ${own ? "out" : "in"}${lead ? " lead" : ""}${held ? " held" : ""}`, data: { id: m.id } },
      group && !own ? h("span", { class: "b-face" }, lead ? avatar(by, 26) : null) : null,
      h("div", { class: "b-box" },
        group && !own && lead ? h("b", { class: "b-name", data: { by } }, nameOf(by)) : null,
        quoted ? h("span", { class: "b-quote" }, h("b", {}, nameOf(personOf(quoted.author))), words(quoted.fixture, quoted.id)) : null,
        inner,
        h("span", { class: "b-meta" }, m.edited ? h("span", {}, "edited") : null, h("time", {}, clock(own ? m.sent : m.shown)), own && m.status ? tick(m.status, 15) : null),
        m.reactions?.length ? h("span", { class: "b-hearts" }, icon("heart", 13), h("span", {}, list(m.reactions.map(([p]) => nameOf(p))))) : null,
        h("button", { type: "button", class: "b-more", data: { focus: "more" }, "aria-label": `More about “${words(m.fixture, m.id)}”`, onclick: more }, icon("down", 16))),
      held ? h("span", { class: "b-held" }, "Waits for a decision") : null);
  }
  #photo(m: MessageView) {
    const f = m.file!;
    const text = { uploading: `Sending, ${f.done} of ${f.total}`, downloading: "Fetching…", refused: "This photo was changed on the way. Songbird doesn’t show it.", gone: "This photo is no longer there.", ready: "" }[f.state];
    const box = h("span", { class: `b-photo ${f.state}` });
    if (f.state === "ready" || f.state === "uploading") box.innerHTML = PHOTO;
    if (text) box.append(h("span", { class: "b-ph-text" }, text));
    return box;
  }
  #voice(m: MessageView, own: boolean) {
    const bars = Array.from({ length: 26 }, (_, i) => 4 + Math.round(Math.abs(Math.sin(i * 1.3) * Math.cos(i * 0.41)) * 16));
    return h("span", { class: `b-voice${m.played ? " played" : ""}` },
      h("button", { type: "button", "aria-label": m.played ? "Played" : "Play the voice note", disabled: own || m.played === true, onclick: () => this.#hands.give({ op: "play", device: this.#device, id: m.id }) }, icon("play", 16)),
      h("span", { class: "bars", "aria-hidden": "true" }, ...bars.map((b) => h("i", { style: `height:${b}px` }))), h("span", {}, "0:07"));
  }

  /** What can be done with a message, and what its author knows of it. */
  #menu(P: Parts, all: MessageView[]) {
    const d = this.#d;
    const m = this.#sheet?.mode === "menu" ? all.find((x) => x.id === this.#sheet?.id) : undefined;
    if (!this.#new(m ? JSON.stringify(m) : "", P.sheet)) return;
    const was = !P.sheet.hidden;
    P.sheet.hidden = !m;
    if (!m) {
      P.sheet.replaceChildren();
      return;
    }
    const own = personOf(m.author) === d.person;
    const close = () => {
      this.#sheet = undefined;
      this.#again();
      P.log.querySelector<HTMLElement>(`[data-id="${m.id}"] .b-more`)?.focus();
    };
    const item = (name: string, i: string, act: () => void) => h("button", { type: "button", class: "sh-item", onclick: () => { close(); act(); } }, icon(i, 19), name);
    const liked = m.reactions?.some(([p]) => p === d.person);
    const change = () => {
      this.#sheet = { id: m.id, mode: "edit" };
      P.field.value = words(m.fixture, m.id);
      P.form.classList.add("full");
      this.#again();
      P.field.focus();
    };
    const know = [h("div", {}, h("dt", {}, "Status"), h("dd", {}, m.status ? tick(m.status, 15) : null, m.status ? STATUS[m.status] : "")), ...m.info.map(([p, r]) => h("div", {}, h("dt", {}, nameOf(p)), h("dd", {}, r ? (STATUS[r as Status] ?? r) : "Not yet")))];
    fill(P.sheet, h("div", { class: "sh", role: "dialog", "aria-label": "Message", onkeydown: (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); close(); } } },
      h("header", {}, h("b", {}, "Message"), h("button", { type: "button", class: "ch-icon", "aria-label": "Close", onclick: close }, icon("close", 18))),
      h("p", { class: "sh-words" }, words(m.fixture, m.id)),
      own ? h("dl", { class: "sh-info" }, ...know) : h("p", { class: "dim" }, `From ${nameOf(personOf(m.author))}, here since ${clock(m.shown)}.`),
      item(liked ? "Take the heart back" : "Like it", "heart", () => this.#hands.give({ op: "react", device: d.alias, id: m.id, reaction: liked ? "" : "heart" })),
      item("Reply", "reply", () => { this.#reply = m.id; this.#again(); P.field.focus(); }),
      own && !m.file && m.fixture !== "voice-note" ? item("Change the words", "edit", change) : null));
    if (!was) P.sheet.querySelector<HTMLElement>("button")?.focus();
  }

  // ------------------------------------------------------------------ a call

  #callView(c: CallView) {
    const d = this.#d;
    if (!this.#new(JSON.stringify([c.id, c.phase, c.video, c.muted, c.camera, c.reconnecting, c.tiles.map((t) => [t.device, t.flowing, t.muted, t.camera])]))) return;
    const focus = this.#body.contains(document.activeElement) ? (document.activeElement as HTMLElement).dataset.focus : undefined;
    const round = (name: string, i: string, cls: string, cmd: Command, on?: boolean) =>
      h("button", { type: "button", class: `ca-btn ${cls}`, data: { focus: name.split(" ")[0]?.toLowerCase() }, "aria-pressed": on === undefined ? undefined : String(on), onclick: () => this.#hands.give(cmd) }, h("i", {}, icon(i, 24)), h("span", {}, name));
    const who = isGroup(c.chat) ? chatName(c.chat) : nameOf(c.chat);
    const face = () => h("div", { class: "ca-face" }, isGroup(c.chat) ? groupAvatar(FRIENDS.filter((x) => x !== d.person), 110) : avatar(c.chat, 110));
    const state = { calling: "Calling…", ringing: "Ringing…", incoming: c.video ? "Video call" : "Call", connecting: "Connecting…", connected: "" }[c.phase];
    this.#tiles.clear();
    if (c.phase === "incoming") {
      fill(this.#body, h("div", { class: "ca" }, face(), h("h3", {}, who), h("p", {}, state),
        h("div", { class: "ca-row" }, round("Decline", "hang", "no", { op: "hang_up", device: d.alias }), round("Answer", c.video ? "video" : "phone", "yes", { op: "answer", device: d.alias }))));
    } else {
      const people = c.tiles.map((t) => this.#tile(t.device, c, t));
      const alone = people.length === 0;
      fill(this.#body, h("div", { class: "ca on" }, h("header", {}, h("b", {}, who), h("span", { data: { timer: "" } }, state)),
        c.reconnecting ? h("p", { class: "ca-warn" }, "No connection. Trying to get back in.") : null,
        alone ? face() : null, alone ? h("p", {}, c.phase === "connected" ? "Nobody else is here yet." : state) : null,
        h("div", { class: "ca-tiles", data: { n: people.length + (c.video && !alone ? 1 : 0) } }, ...people, c.video && !alone ? this.#tile(d.alias, c) : null),
        h("div", { class: "ca-row" }, round(c.muted ? "Unmute" : "Mute", c.muted ? "micoff" : "mic", c.muted ? "set" : "", { op: "mute", device: d.alias, on: !c.muted }, c.muted),
          c.video ? round("Camera", c.camera ? "video" : "vidoff", c.camera ? "" : "set", { op: "camera", device: d.alias, on: !c.camera }, c.camera) : null,
          round("Leave", "hang", "no", { op: "hang_up", device: d.alias }))));
    }
    if (focus) this.#body.querySelector<HTMLElement>(`[data-focus="${focus}"]`)?.focus();
    this.frame(this.#at);
  }
  #tile(device: string, c: CallView, t?: Tile) {
    const who = personOf(device), own = !t;
    const camera = t ? t.camera : c.camera, muted = t ? t.muted : c.muted, stale = t ? !t.flowing : false;
    const box = h("div", { class: `ca-tile${stale ? " stale" : ""}${own ? " own" : ""}`, data: { tile: device, who } });
    if (c.video && camera) {
      const b = bust(who);
      this.#tiles.set(device, b);
      box.append(b.node);
      b.pose({ ...b.base, open: stale ? 0.4 : 0, tilt: stale ? 4 : 0 });
    } else box.append(h("span", { class: "ca-still" }, avatar(who, 64)));
    box.append(h("span", { class: "ca-name" }, muted ? icon("micoff", 13) : null, own ? "You" : nameOf(who)));
    if (stale) box.append(h("span", { class: "ca-gone", data: { gone: "" } }, "Nothing new"));
    return box;
  }
}
