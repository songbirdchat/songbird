// Small pictures: a view of the sea at three hours, a map, a sticker, and what the stories show.
import { REST, LOOKS, figure } from "../stage/people";
import { INK } from "../stage/set";
import { el, g } from "../stage/svg";

const svg = (view: string, inner: string, more: Record<string, string> = {}) => {
  const s = el("svg", { viewBox: view, "aria-hidden": "true", ...more });
  s.innerHTML = inner;
  return s;
};
const HOURS = {
  noon: ["#9AD0DA", "#E9F5EE", "#2E7F92", "#F2D7A0", "#FFFDF4"],
  dusk: ["#E8795B", "#F9C98A", "#6B4A86", "#C98764", "#FFF0C8"],
  night: ["#1D1A44", "#3E3374", "#15143A", "#4C3E6E", "#F4EBD0"],
};
/** `tall` is the same view for a story: narrower, with everything in it. */
export function sea(at: keyof typeof HOURS, tall = false): SVGElement {
  const [top, low, water, sand, sun] = HOURS[at];
  const y = { noon: 62, dusk: 82, night: 48 }[at];
  if (tall) return svg("0 0 90 150", `<path fill="${top}" d="M0 0h90v80H0z"/><path fill="${low}" d="M0 44c30-8 60-8 90 0v40H0z"/><circle cx="62" cy="66" r="13" fill="${sun}"/><path fill="${water}" d="M0 76h90v60H0z"/><path stroke="${sun}" stroke-width="2" stroke-linecap="round" opacity=".7" d="M50 84h26M46 91h32M54 98h18"/><path d="M28 98V62l20 30z" fill="#FFFDF4" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/><path d="M20 98h34l-6 8H26z" fill="#C2552D" stroke="${INK}" stroke-width="2" stroke-linejoin="round"/><path fill="${sand}" d="M0 118c30-8 60-6 90 2v30H0z"/>`, { preserveAspectRatio: "xMidYMid slice" });
  return svg("0 0 160 150", `<path fill="${top}" d="M0 0h160v96H0z"/><path fill="${low}" d="M0 58c40-10 110-10 160 0v38H0z"/><circle cx="112" cy="${y}" r="15" fill="${sun}"/><path fill="${water}" d="M0 92h160v40H0z"/><path stroke="${sun}" stroke-width="3" stroke-linecap="round" opacity=".7" d="M98 100h28M92 108h38M102 116h20"/><path fill="${sand}" d="M0 126c46-12 104-8 160 4v20H0z"/><path d="M30 112V70l24 34z" fill="#FFFDF4" stroke="${INK}" stroke-width="2.5" stroke-linejoin="round"/><path d="M22 112h38l-7 9H29z" fill="#C2552D" stroke="${INK}" stroke-width="2.5" stroke-linejoin="round"/>`, { preserveAspectRatio: "xMidYMid slice" });
}
/** A friend without the phone, from the knees up. */
export function person(who: string, view: string, look: Record<string, number> = {}): SVGElement {
  const f = figure(who);
  f.pose({ ...REST, ...LOOKS[who]?.base, phoneY: 40, otherY: 10, glow: 0, gazeX: 0, gazeY: 0, lid: .05, mouth: .7, tilt: 3, ...look });
  for (const x of f.node.querySelectorAll("[data-phone]")) x.remove();
  return el("svg", { viewBox: view, "aria-hidden": "true" }, g({}, f.node));
}
export function art(name: "map" | "sami"): SVGElement {
  if (name === "sami") return person("sami", "-110 -350 220 230", { mouth: -.9, browTilt: 1, lid: .4, tilt: -6 });
  return svg("0 0 230 130", `<path fill="#EDE7DA" d="M0 0h230v130H0z"/><path fill="#BFDCD8" d="M150 0h80v130h-52c10-30-20-40-14-70 4-22-10-38-14-60z"/><path fill="#CFE0BC" d="M20 74h54v40H20z"/><g fill="none" stroke="#fff" stroke-width="8"><path d="M-6 48h160M46-6v142M104-6v142M-6 100c60 0 100-8 160 6"/></g><path fill="none" stroke="#4B3FA8" stroke-width="5" stroke-linecap="round" stroke-dasharray="1 10" d="M46 118V48h58"/>`, { preserveAspectRatio: "xMidYMid slice" });
}
