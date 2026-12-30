// The friends' faces for avatars and call tiles, from the same drawings as the station.
import { LOOKS, REST, figure } from "../stage/people";
import { el, g } from "../stage/svg";

let sheet: SVGSVGElement | undefined;
/** Every face is drawn once and shown many times. */
function sprite() {
  if (sheet) return;
  sheet = el("svg", { width: 0, height: 0, "aria-hidden": "true", class: "sprite" });
  for (const who of Object.keys(LOOKS)) {
    const f = figure(who);
    f.pose({ ...REST, ...LOOKS[who]?.base, tilt: 3, gazeX: 0, gazeY: 0, lid: 0.05, turn: 0.1, mouth: 0.6, glow: 0, phoneY: 40, otherY: 10 });
    for (const x of f.node.querySelectorAll("[data-phone]")) x.remove();
    sheet.append(el("symbol", { id: `face-${who}`, viewBox: "-78 -334 156 156" }, g({}, f.node)));
  }
  document.body.append(sheet);
}
const PAPER: Record<string, string> = { mara: "#F6C48C", lia: "#BFDCD8", sami: "#E9D3AE", noa: "#D9CCF0" };

export function avatar(who: string, size = 40): HTMLElement {
  const box = document.createElement("span");
  box.className = "avatar";
  box.style.cssText = `width:${size}px;height:${size}px`;
  if (LOOKS[who]) {
    sprite();
    box.style.background = PAPER[who] ?? "#ddd";
    box.append(el("svg", { width: size, height: size, "aria-hidden": "true" }, el("use", { href: `#face-${who}` })));
  } else {
    const n = Number(who.split("-")[1]) || 0;
    box.classList.add("initial");
    box.style.background = `var(--avatar-${((who.length * 7 + n) % 8) + 1})`;
    box.textContent = who.startsWith("traveller-") ? String(n) : (who[0] ?? "").toUpperCase();
  }
  return box;
}
/** The group: two of its faces, one over the other. */
export function groupAvatar(who: string[], size = 40): HTMLElement {
  const box = document.createElement("span");
  box.className = "avatar pair";
  box.style.cssText = `width:${size}px;height:${size}px`;
  for (const w of who.slice(0, 2)) box.append(avatar(w, Math.round(size * 0.68)));
  return box;
}
/** A person on a call: head and shoulders, moved by `pose`. */
export function bust(who: string) {
  const f = figure(who);
  for (const x of f.node.querySelectorAll("[data-phone]")) x.remove();
  const node = el("svg", { viewBox: "-120 -350 240 270", preserveAspectRatio: "xMidYMid slice", "aria-hidden": "true" }, f.node);
  return { node, pose: f.pose, base: { ...REST, ...LOOKS[who]?.base, phoneY: 40, otherY: 10, glow: 0.5, tilt: 0, gazeY: 0, gazeX: 0, lid: 0.08, turn: 0.1 } };
}
