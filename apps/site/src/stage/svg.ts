// Small helpers for drawing.
const NS = "http://www.w3.org/2000/svg";
export type Attrs = Record<string, string | number>;

export function el<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Attrs = {}, ...kids: (SVGElement | null)[]): SVGElementTagNameMap[K] {
  const e = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
  for (const k of kids) if (k) e.append(k);
  return e;
}
export const g = (attrs: Attrs = {}, ...kids: (SVGElement | null)[]) => el("g", attrs, ...kids);
/** Markup to a group: the sets are drawn as text, which is far easier to read. */
export function draw(markup: string, attrs: Attrs = {}): SVGGElement {
  const node = g(attrs);
  node.innerHTML = markup;
  return node;
}
export const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
export const clamp = (v: number, a = 0, b = 1) => Math.min(b, Math.max(a, v));
export const r1 = (n: number) => Math.round(n * 10) / 10;

/** The line every contour is drawn with. */
export const INK = "#2B1F4F";

/** Two-bone reach: where the elbow is when a hand goes from `s` toward `h`. */
export function reach(sx: number, sy: number, hx: number, hy: number, upper: number, fore: number, bend: 1 | -1) {
  let dx = hx - sx, dy = hy - sy;
  const far = Math.hypot(dx, dy) || 1;
  const d = clamp(far, Math.abs(upper - fore) + 1, upper + fore - 1);
  dx *= d / far;
  dy *= d / far;
  const a = Math.acos(clamp((upper * upper + d * d - fore * fore) / (2 * upper * d), -1, 1));
  const at = Math.atan2(dy, dx) + a * bend;
  return { ex: sx + Math.cos(at) * upper, ey: sy + Math.sin(at) * upper, hx: sx + dx, hy: sy + dy };
}

/** A repeatable number in 0..1 from any number of whole ones: the picture has no other chance. */
export function dice(...n: number[]): number {
  let h = 2166136261;
  for (const v of n) {
    h ^= v | 0;
    h = Math.imul(h, 16777619);
    h ^= h >>> 13;
  }
  h = Math.imul(h ^ (h >>> 16), 2246822507);
  return ((h ^ (h >>> 13)) >>> 0) / 4294967296;
}
