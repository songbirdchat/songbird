// Rush hour: sixty-four phones are too many to draw as people. They are lamps on a board, each a
// button, with a search and the numbers that matter.
import type { SimEvent, Snapshot } from "../engine/types";
import { nameOf } from "../story/cast";
import { behind } from "../story/tell";
import { h, plural } from "./dom";

export class Crowd {
  readonly node: HTMLElement;
  #lamps = h("div", { class: "cr-lamps", role: "group", "aria-label": "Phones in the group" });
  #of = new Map<string, HTMLButtonElement>();
  #find = h("input", { type: "search", placeholder: "Find a traveller", "aria-label": "Find a traveller by number", inputmode: "numeric" });
  #pick: (d: string) => void;

  constructor(pick: (d: string) => void) {
    this.#pick = pick;
    this.node = h("section", { class: "crowd", hidden: true, "aria-label": "Rush hour" }, h("header", {}, h("h3", {}, "Rush hour"), this.#find), this.#lamps,
      h("p", { class: "cr-key" }, h("i", { data: { state: "ok" } }), "has read everything", h("i", { data: { state: "behind" } }), "has some to read", h("i", { data: { state: "off" } }), "no signal or closed"));
    this.#find.addEventListener("input", () => {
      const q = this.#find.value.replace(/\D/g, "");
      for (const [d, b] of this.#of) b.classList.toggle("found", q !== "" && d === `traveller-${Number(q)}.phone`);
    });
    this.#find.addEventListener("keydown", (e) => {
      const d = `traveller-${Number(this.#find.value.replace(/\D/g, ""))}.phone`;
      if (e.key === "Enter" && this.#of.has(d)) this.#pick(d);
    });
  }
  draw(s: Snapshot, selected: string) {
    if (this.#of.size !== s.devices.length) {
      this.#of.clear();
      this.#lamps.replaceChildren();
      for (const d of s.devices) {
        const b = h("button", { type: "button", onclick: () => this.#pick(d.alias) }, d.alias.replace(/\D/g, ""));
        this.#of.set(d.alias, b);
        this.#lamps.append(b);
      }
    }
    for (const d of s.devices) {
      const b = this.#of.get(d.alias);
      const n = behind(d);
      const state = !d.signal || d.app !== "running" ? "off" : n ? "behind" : "ok";
      if (!b) continue;
      b.dataset.state = state;
      b.setAttribute("aria-pressed", String(d.alias === selected));
      b.setAttribute("aria-label", `${nameOf(d.person)}: ${state === "off" ? "no signal or closed" : n ? `${n} to read` : "has everything"}`);
    }
  }
  say(s: Snapshot, events: SimEvent[]): string {
    const all = s.devices.reduce((n, d) => n + behind(d), 0);
    const late = s.devices.filter((d) => behind(d) > 0).length;
    const taken = events.reduce((n, e) => n + (e.kind === "slot_taken" ? 1 : 0), 0);
    const log = events.reduce((n, e) => n + (e.kind === "appended" ? 1 : 0), 0);
    return `The log has ${plural(log, "entry", "entries")}. ${plural(taken, "time")} two phones wanted the same place. ${late ? `${plural(late, "phone")} still ${late === 1 ? "has" : "have"} ${all} to read.` : "Everyone has read everything."}`;
  }
}
