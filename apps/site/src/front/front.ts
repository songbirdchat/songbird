// The home page's own parts, above and below the live scene.
import { avatar, bust, groupAvatar } from "../app/faces";
import { fill, h, icon } from "../ui/dom";
import { person, sea } from "./art";
import { friends, whileSeen } from "./friends";
import { phone } from "./phone";
import { THEMES } from "./themes";

const one = (css: string) => document.querySelector<HTMLElement>(css);
const ICONS = import.meta.glob<string>("../../../desktop/assets/icon/*.svg", { eager: true, query: "?url", import: "default" });
/** In the order the apps show them. */
const ORDER = ["songbird", "night", "paper", "lavender", "aurora", "ember", "glacier", "bloom", "lagoon", "iris", "honey", "mint", "sky", "blush", "graphite"];

function room(at: HTMLElement) {
  const people = ["mara", "lia", "sami", "noa"].map((who, n) => ({ who, n, b: bust(who), tile: h("div", { class: "ca-tile", data: { who } }) }));
  for (const p of people) p.tile.append(p.b.node, h("span", { class: "ca-name" }, p.who[0]!.toUpperCase() + p.who.slice(1)));
  const key = (name: string, kind = "") => h("i", { class: kind }, icon(name, 24));
  fill(at, h("div", { class: "rm-tiles" }, ...people.map((p) => p.tile)), h("div", { class: "rm-bar" }, h("span", {}, h("b", {}, "Coast weekend"), "12:08"), h("span", { class: "rm-keys" }, key("mic"), key("video"), key("laptop"), key("people"), key("hang", "no")), h("span", {}, icon("info", 18), "End-to-end encrypted")));
  whileSeen(at, (t) => {
    const speaker = Math.floor(t / 3_200) % people.length;
    for (const { n, b, tile } of people) {
      const speaks = n === speaker, beat = t / 1_000 + n * 1.7;
      tile.classList.toggle("speaks", speaks);
      const talk = speaks && t > 0 ? Math.max(0, Math.sin(beat * 13) * .5 + Math.sin(beat * 7.3) * .4) : 0;
      b.pose({ ...b.base, open: talk, mouth: speaks ? .4 : .55, tilt: Math.sin(beat * .7) * 3, gazeX: speaks ? 0 : (speaker % 2 === n % 2 ? 0 : n % 2 ? -.6 : .6), turn: Math.sin(beat * .5) * .18, rise: Math.sin(beat * 1.3) * 1.4, lid: Math.sin(beat * 1.1) > .985 ? .9 : .06 });
    }
  });
}

function tales(at: HTMLElement) {
  const top = (who: string, when: string) => h("header", {}, avatar(who, 30), h("b", {}, who[0]!.toUpperCase() + who.slice(1)), h("small", {}, when));
  fill(at,
    h("div", { class: "tale", data: { k: "a" } }, sea("dusk", true), top("lia", "8 min"), h("p", {}, "First one at the sea buys the ice cream")),
    h("div", { class: "tale", data: { k: "b" } }, person("noa", "-104 -346 208 330", { mouth: .2, lid: .25 }), top("noa", "1 h"), h("p", {}, "Umbrella: brought. Rain: obviously.")),
    h("div", { class: "tale", data: { k: "c" } }, top("sami", "3 h"), h("p", {}, "Who has my other sock?")));
}

function desk(at: HTMLElement) {
  const line = (who: string, name: string, last: string, on = false) => h("div", { class: "li-row", "aria-current": on ? "true" : undefined }, who === "group" ? groupAvatar(["lia", "sami"], 40) : avatar(who, 40), h("span", { class: "li-text" }, h("b", {}, name), h("span", {}, last)));
  const b = (by: string, s: string) => h("div", { class: `b lead ${by === "mara" ? "out" : "in"}` }, h("div", { class: "b-box" }, h("span", { class: "b-text" }, s)));
  const said: [string, string][] = [["noa", "Did you pack the charger?"], ["mara", "Which one?"], ["noa", "Any. Please."], ["mara", "I’m at my desk, I’ll look."]];
  const chat = (n: number) => h("div", { class: "ch-pane" }, h("div", { class: "ch-head" }, h("span", { class: "ch-icon" }, icon("back")), avatar("noa", 36), h("div", { class: "ch-title" }, h("b", {}, "Noa"), h("span", {}, "Online")), h("span", { class: "ch-icon" }, icon("phone")), h("span", { class: "ch-icon" }, icon("video"))), h("div", { class: "ch-log" }, ...said.slice(-n).map(([by, s]) => b(by, s))), h("div", { class: "co" }, h("div", { class: "co-form" }, h("span", { class: "x-field" }, "Message"), h("span", { class: "co-side" }, icon("mic")))));
  fill(at,
    h("div", { class: "screen wide" }, h("div", { class: "ph-body" }, h("div", { class: "ch-side" }, h("h3", {}, "Chats"), line("noa", "Noa", "I’m at my desk, I’ll look.", true), line("group", "Coast weekend", "Sami: Coffee for everyone?"), line("lia", "Lia", "On the train already!"), line("sami", "Sami", "Voice message")), chat(4))),
    h("div", { class: "screen", "data-os": "ios" }, h("div", { class: "ph-top" }, h("span", {}, "17:36"), h("span", { class: "ph-cam" }), h("span", { class: "ph-signal", "data-on": "true" }, ...Array.from({ length: 4 }, () => h("i")))), h("div", { class: "ph-body" }, chat(4))));
}

function yours(at: HTMLElement) {
  const dark = matchMedia("(prefers-color-scheme: dark)");
  let now = 0;
  const wear = () => {
    const [canvas, bubble, on, soft] = THEMES[now]![dark.matches ? "dark" : "light"];
    for (const [k, v] of Object.entries({ canvas, bubble, on, soft })) at.style.setProperty(`--t-${k}`, v);
  };
  const swatches = at.querySelector("[data-swatches]")!;
  THEMES.forEach((t, i) => {
    const b = h("button", { type: "button", "aria-pressed": String(i === 0), onclick: () => {
      now = i;
      for (const x of swatches.children) x.setAttribute("aria-pressed", String(x === b));
      wear();
    } }, h("i"), t.name);
    (b.firstElementChild as HTMLElement).style.background = t.light[1];
    swatches.append(b);
  });
  dark.addEventListener("change", wear);
  wear();
  const icons = at.querySelector("[data-icons]")!;
  for (const name of ORDER) {
    const src = Object.entries(ICONS).find(([p]) => p.endsWith(`/${name}.svg`))?.[1];
    if (src) icons.append(h("img", { src, alt: name[0]!.toUpperCase() + name.slice(1), width: 64, height: 64, loading: "lazy" }));
  }
}

function lockers(at: HTMLElement) {
  const note = one("[data-locker-note]")!;
  const open = (b: HTMLElement) => {
    for (const x of at.children) x.setAttribute("aria-pressed", String(x === b));
    note.textContent = b.dataset.note ?? "";
  };
  for (const b of at.querySelectorAll("button")) {
    b.prepend(h("i", {}, h("em", {}, icon("feather", 30))), h("u"));
    b.addEventListener("click", () => open(b));
  }
  open(at.querySelector<HTMLElement>("[aria-pressed=true]")!);
}

export function front() {
  for (const x of document.querySelectorAll<HTMLElement>("[data-face]")) x.replaceWith(avatar(x.dataset.face ?? "", Number(x.dataset.size) || 40));
  const parts: [string, (at: HTMLElement) => void][] = [["[data-friends]", friends], ["[data-chat]", (at) => phone(at, one("[data-picks]")!)], ["[data-room]", room], ["[data-tales]", tales], ["[data-desk]", desk], ["#yours", yours], ["[data-lockers]", lockers],
    ["[data-pair]", (at) => at.append(person("noa", "-130 -350 260 372"), person("sami", "-130 -350 260 372"))]];
  for (const [css, make] of parts) {
    const at = one(css);
    if (at) make(at);
  }
}
