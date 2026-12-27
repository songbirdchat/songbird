// The simulator's front door: a departure board, three tickets, and the journeys behind them.
import { JOURNEYS, inJourney, type Experiment, type JourneyId } from "../story/experiments";
import { h, icon } from "./dom";

const K = `stroke="#2B1F4F" stroke-width="3" stroke-linejoin="round" stroke-linecap="round"`;
/** The ticket's own picture of its journey. */
const ART: Record<JourneyId, string> = {
  platform: `<rect width="260" height="150" fill="#F9CF97"/><circle cx="186" cy="74" r="34" fill="#FFF3D6"/><path d="M0 104 30 80 58 98 96 72 130 96 170 78 210 100 260 82V150H0Z" fill="#E09A6A"/><path d="M0 0H260V22H0Z" fill="#8A5E86" ${K}/><path d="M0 22h20l-10 11zM20 22h20l-10 11zM40 22h20l-10 11zM60 22h20l-10 11zM80 22h20l-10 11zM100 22h20l-10 11zM120 22h20l-10 11zM140 22h20l-10 11zM160 22h20l-10 11zM180 22h20l-10 11zM200 22h20l-10 11zM220 22h20l-10 11zM240 22h20l-10 11z" fill="#C98F7E" stroke="#2B1F4F" stroke-width="2"/><path d="M46 22V128M214 22V128" stroke="#2B1F4F" stroke-width="12"/><path d="M46 22V128M214 22V128" stroke="#7D5A94" stroke-width="6"/><rect x="70" y="62" width="126" height="56" rx="9" fill="#EFE4D2" ${K}/><path d="M71 72H195" stroke="#4B3FA8" stroke-width="7"/><rect x="82" y="80" width="26" height="20" rx="4" fill="#5E4C8E" ${K}/><rect x="116" y="80" width="26" height="20" rx="4" fill="#5E4C8E" ${K}/><rect x="152" y="78" width="28" height="38" rx="4" fill="#D8CBE0" ${K}/><circle cx="95" cy="120" r="7" fill="#3A2D62" ${K}/><circle cx="172" cy="120" r="7" fill="#3A2D62" ${K}/><path d="M0 128H260V150H0Z" fill="#E0AE84" ${K}/><path d="M0 134H260" stroke="#F2C35B" stroke-width="4"/><circle cx="130" cy="44" r="15" fill="#FFF6E4" ${K}/><path d="M130 34V44L137 48" fill="none" ${K}/>`,
  tunnel: `<rect width="260" height="150" fill="#3E6B7C"/><circle cx="214" cy="26" r="13" fill="#FFF4D8"/><path d="M0 74 40 40 74 66 120 26 170 64 208 42 260 78V150H0Z" fill="#2F5566"/><path d="M18 150V92C40 66 78 58 130 58S222 66 242 92V150Z" fill="#5C4636" ${K}/><path d="M18 92C40 66 78 58 130 58S222 66 242 92" fill="none" stroke="#6FA06B" stroke-width="7"/><path d="M40 134V106C40 92 52 84 66 84H194C208 84 220 92 220 106V134Z" fill="#231A38" stroke="#8E8794" stroke-width="6"/><rect x="58" y="96" width="140" height="32" rx="7" fill="#E6DCC9" ${K}/><path d="M66 102h24v13H66zM98 102h24v13H98zM130 102h24v13h-24zM162 102h28v13h-28z" fill="#FFE3A0" stroke="#2B1F4F" stroke-width="2"/><path d="M59 121H197" stroke="#4B3FA8" stroke-width="4"/><path d="M0 134H260" ${K}/><path d="M112 58V40H146V58M106 42 129 28 152 42Z" fill="#E9D3AE" ${K}/><path d="M106 42 129 28 152 42Z" fill="#4B3FA8" ${K}/><path d="M129 58V84" stroke="#A99CF2" stroke-width="3"/>`,
  evening: `<rect width="260" height="150" fill="#2B2452"/><path d="M20 34 14 58M58 20 52 44M96 36 90 60M150 14 144 38M196 30 190 54M238 18 232 42M118 66 112 90M212 70 206 94" stroke="#B8B2E8" stroke-width="2" opacity=".7"/><path d="M60 120V64C60 34 92 20 130 18H260" fill="none" stroke="#2B1F4F" stroke-width="12"/><path d="M60 120V64C60 34 92 20 130 18H260" fill="none" stroke="#7F72C0" stroke-width="7"/><rect x="0" y="40" width="46" height="80" fill="#5A3B6E" ${K}/><rect x="9" y="50" width="26" height="24" rx="3" fill="#F4BE74" ${K}/><rect x="9" y="88" width="26" height="32" rx="3" fill="#F2B45E" ${K}/><path d="M98 20V48" ${K}/><path d="M84 58a14 12 0 0 1 28 0Z" fill="#4B3FA8" ${K}/><path d="M86 60 70 120H126L110 60Z" fill="#FFC766" opacity=".35"/><rect x="134" y="54" width="140" height="58" rx="10" fill="#3E7F8C" ${K}/><path d="M135 64H260" stroke="#F2C35B" stroke-width="5"/><rect x="148" y="72" width="46" height="26" rx="5" fill="#FFE2A6" ${K}/><rect x="206" y="72" width="46" height="26" rx="5" fill="#FFE2A6" ${K}/><path d="M0 120H260V150H0Z" fill="#1C1738" ${K}/><path d="M76 130h42M82 138h30M152 130h80M168 138h50M10 130h28" stroke="#F2B45E" stroke-width="4" stroke-linecap="round" opacity=".8"/>`,
};

export class Board {
  readonly node: HTMLElement;
  #rail = h("div", { class: "rail", role: "group", "aria-label": "Three journeys" });
  #stops = h("div", { class: "stops", role: "group" });
  #open: JourneyId | undefined;
  #still: boolean;
  #busy = false;
  onPick: (x: Experiment) => Promise<void> | void = () => {};
  onClose: () => void = () => {};

  constructor(still: boolean, free: () => void) {
    this.#still = still;
    this.#stops.hidden = true;
    for (const j of JOURNEYS) {
      const b = h("button", { type: "button", class: "ticket", "aria-expanded": "false", data: { journey: j.id }, onclick: () => this.open(j.id) },
        h("span", { class: "ticket-paper" }, h("b", {}, j.title), h("span", { class: "q" }, j.question), h("span", { class: "w" }, j.word), icon("feather", 58)), h("span", { class: "hole" }));
      b.querySelector(".ticket-paper")?.insertAdjacentHTML("afterbegin", `<svg class="art" viewBox="0 0 260 150" aria-hidden="true">${ART[j.id]}</svg>`);
      b.querySelector(".ticket-paper > svg:last-child")?.setAttribute("class", "emboss");
      this.#rail.append(b);
    }
    this.#rail.addEventListener("keydown", (e) => {
      const all = [...this.#rail.children] as HTMLElement[];
      const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
      if (!step) return;
      e.preventDefault();
      all[(all.indexOf(document.activeElement as HTMLElement) + step + all.length) % all.length]?.focus();
    });
    const close = h("button", { type: "button", hidden: true, onclick: () => this.onClose() }, "Back to the run");
    this.#close = close;
    this.node = h("section", { class: "board", "aria-label": "Choose an experiment" },
      h("div", { class: "board-top" }, h("a", { class: "brand", href: "/" }, icon("feather", 32), "Songbird"), h("span", { class: "board-acts" }, close, " ", h("button", { type: "button", onclick: () => { free(); } }, "Just let me play"))),
      h("div", { class: "flaps" }, h("h1", {}, "Where would you like to break it?"), h("p", {}, "Four friends, one chat, and you at the signal lever. Everything runs in your browser.")), this.#rail, this.#stops);
  }
  #close: HTMLElement;
  /** The board can be left again when a run is behind it. */
  over(run: boolean) {
    this.#close.hidden = !run;
  }

  open(j: JourneyId) {
    if (this.#busy) return;
    this.#open = j;
    this.node.dataset.journey = j;
    for (const t of this.#rail.children) t.setAttribute("aria-expanded", String((t as HTMLElement).dataset.journey === j));
    this.#rail.querySelector(`[data-journey="${j}"]`)?.scrollIntoView({ inline: "center", block: "nearest", behavior: this.#still ? "auto" : "smooth" });
    this.#stops.hidden = false;
    this.#stops.setAttribute("aria-label", JOURNEYS.find((x) => x.id === j)?.title ?? "");
    this.#stops.replaceChildren(...inJourney(j).map((x) => h("button", { type: "button", onclick: () => void this.#go(x) }, h("b", {}, x.title), h("span", {}, x.question))));
    if (matchMedia("(max-width: 760px)").matches) this.#stops.scrollIntoView({ block: "nearest", behavior: this.#still ? "auto" : "smooth" });
  }
  async #go(x: Experiment) {
    if (this.#busy) return;
    this.#busy = true;
    const ticket = this.#rail.querySelector<HTMLElement>(`[data-journey="${this.#open}"]`);
    const hole = ticket?.querySelector<HTMLElement>(".hole");
    ticket?.classList.add("punched");
    await this.onPick(x);
    if (!this.#still && hole) {
      // The hole in the paper becomes the station clock, and the station opens behind it.
      const r = hole.getBoundingClientRect();
      this.node.style.setProperty("--x", `${r.left + r.width / 2}px`);
      this.node.style.setProperty("--y", `${r.top + r.height / 2}px`);
      await new Promise((ok) => setTimeout(ok, 190));
      this.node.classList.add("leaves");
      await new Promise((ok) => setTimeout(ok, 620));
    }
    this.leave();
  }
  leave() {
    this.node.remove();
    this.node.classList.remove("leaves");
    for (const t of this.#rail.children) t.classList.remove("punched");
    this.#busy = false;
  }
}
