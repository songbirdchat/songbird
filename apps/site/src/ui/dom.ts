// A page is built from plain elements. Text always goes in as text.
type Kid = Node | string | number | null | undefined | false;
type Props = Record<string, unknown>;

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Props = {}, ...kids: Kid[]): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === null || v === false) continue;
    if (k.startsWith("on") && typeof v === "function") e.addEventListener(k.slice(2), v as EventListener);
    else if (k === "class") e.className = String(v);
    else if (k === "style") e.style.cssText = String(v);
    else if (k === "data") Object.assign(e.dataset, v);
    else e.setAttribute(k, v === true ? "" : String(v));
  }
  add(e, ...kids);
  return e;
}
export function add(to: Node, ...kids: Kid[]) {
  for (const k of kids) if (k !== null && k !== undefined && k !== false) to.appendChild(typeof k === "object" ? k : document.createTextNode(String(k)));
}
export function fill(to: Element, ...kids: Kid[]) {
  to.replaceChildren();
  add(to, ...kids);
}
/** Sets text only when it differs, so that a reader's selection stays. */
export function say(to: Element, text: string) {
  if (to.textContent !== text) to.textContent = text;
}

/** Keeps a list of elements in step with a list of things: one is made anew only when its
 * picture (`sign`) changes, so focus, selection and scroll stay where they are. */
export function keep<T>(to: Element, things: T[], key: (t: T) => string, sign: (t: T) => string, make: (t: T) => HTMLElement) {
  const old = new Map([...to.children].map((c) => [(c as HTMLElement).dataset.key ?? "", c as HTMLElement]));
  things.forEach((t, i) => {
    const k = key(t), s = sign(t);
    let e = old.get(k);
    if (!e || e.dataset.sign !== s) {
      const next = make(t);
      next.dataset.key = k;
      next.dataset.sign = s;
      if (e) {
        const focus = e.contains(document.activeElement) ? (document.activeElement as HTMLElement).dataset.focus : undefined;
        next.classList.add("kept");
        e.replaceWith(next);
        if (focus) next.querySelector<HTMLElement>(`[data-focus="${focus}"]`)?.focus();
      }
      e = next;
    }
    old.delete(k);
    if (to.children[i] !== e) to.insertBefore(e, to.children[i] ?? null);
  });
  for (const e of old.values()) e.remove();
}

/** Line drawings for controls, on a 24-unit field. */
const ICONS: Record<string, string> = {
  play: "M7 4.500v15l12-7.500z", pause: "M8 5v14M16 5v14", next: "M5 5l9 7-9 7zM18 5v14", prev: "M19 5l-9 7 9 7zM6 5v14",
  again: "M4 12a8 8 0 1 0 2.500-5.800M4 4v5h5", share: "M12 15V3M8 7l4-4 4 4M5 12v7a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-7", more: "M5 12h.02M12 12h.02M19 12h.02M5 11.500v1M12 11.500v1M19 11.500v1",
  phoneish: "M8 3h8a1.500 1.500 0 0 1 1.500 1.500v15A1.500 1.500 0 0 1 16 21H8a1.500 1.500 0 0 1-1.500-1.500v-15A1.500 1.500 0 0 1 8 3M10.500 18h3", laptop: "M5 5h14v11H5zM2.500 19h19",
  close: "M6 6l12 12M18 6 6 18", back: "M15 5l-7 7 7 7", phone: "M5 3h4l2 5-2.500 1.500a12 12 0 0 0 6 6L16 13l5 2v4a2 2 0 0 1-2 2A16 16 0 0 1 3 5a2 2 0 0 1 2-2",
  video: "M3 7a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM16 10l5-3v10l-5-3", mic: "M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3M5 11a7 7 0 0 0 14 0M12 18v3",
  micoff: "M9 6a3 3 0 0 1 6 0v5M15 14.500A3 3 0 0 1 9 12v-1M5 11a7 7 0 0 0 11 5.700M19 11a7 7 0 0 1-.6 2.800M12 18v3M4 4l16 16", vidoff: "M8 5h6a2 2 0 0 1 2 2v6M16 16v1a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 1-1.700M16 10l5-3v10M3 3l18 18",
  hang: "M3 14c0-2 4-5 9-5s9 3 9 5v2l-5 1v-3a14 14 0 0 0-8 0v3l-5-1z", photo: "M4 5h16a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1M3 16l5-5 4 4 3-3 6 6M15.500 9h.01",
  send: "M4 12 20 4l-5 16-3.500-6.500zM11.500 13.500 20 4", info: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 11v5M12 8h.01", heart: "M12 20S4 15 4 9a4 4 0 0 1 8-1.500A4 4 0 0 1 20 9c0 6-8 11-8 11", edit: "M4 20l1-4L16 5l3 3L8 19zM14 7l3 3",
  reply: "M9 7 4 12l5 5M4 12h9a7 7 0 0 1 7 7", branch: "M6 4v16M6 14c0-5 12-2 12-8M18 6h.01M15 6a3 3 0 1 0 6 0 3 3 0 0 0-6 0", heal: "M12 5v14M5 12h14", expand: "M9 4H4v5M15 4h5v5M9 20H4v-5M15 20h5v-5",
  people: "M9 11a3.500 3.500 0 1 0 0-7 3.500 3.500 0 0 0 0 7M2.500 20a6.500 6.500 0 0 1 13 0M16 4.500a3.500 3.500 0 0 1 0 6.500M18 14.500a6.500 6.500 0 0 1 3.500 5.500", down: "M6 9l6 6 6-6", right: "M9 5l7 7-7 7", dice: "M5 4h14a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1M8.500 8.500h.01M15.500 15.500h.01M12 12h.01", save: "M12 4v11M8 11l4 4 4-4M5 20h14",
  eye: "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6", smile: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M8.500 14a4 4 0 0 0 7 0M9 9.500h.01M15 9.500h.01", check: "M5 12.500 9.500 17 19 7.500", feather: "M12.670 19a2 2 0 0 0 1.420-.590l6.300-6.310a6 6 0 0 0-8.490-8.490L5.600 9.920A2 2 0 0 0 5 11.340V19zM16 8 2 22M17.500 15H9",
};
export function icon(name: keyof typeof ICONS | string, size = 20): SVGSVGElement {
  const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  for (const [k, v] of Object.entries({ viewBox: "0 0 24 24", width: size, height: size, fill: name === "play" ? "currentColor" : "none", stroke: "currentColor", "stroke-width": 1.9, "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" })) s.setAttribute(k, String(v));
  const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
  p.setAttribute("d", ICONS[name] ?? "");
  s.append(p);
  return s;
}
/** `8.4 s`, `1:06`, `6 h 1 min`, `31 days`. */
export function span(ms: number): string {
  const s = Math.round(ms) / 1000;
  if (s < 60) return `${s < 10 ? s.toFixed(1) : Math.round(s)} s`;
  if (s < 3600) return `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")} min`;
  if (s < 86_400) return `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`;
  return `${Math.floor(s / 86_400)} days`;
}
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
/** "Sami, Noa and Lia". */
export const list = (names: string[]) => (names.length < 2 ? (names[0] ?? "") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`);
/** The time on everyone's clock: the story starts at 17:36. */
export function clock(ms: number): string {
  const m = 17 * 60 + 36 + Math.floor(ms / 60_000);
  return `${String(Math.floor(m / 60) % 24).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
}
