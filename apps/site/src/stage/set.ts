// What every setting has: layers with depth, places for the four friends, a way for the wires,
// camera frames, and its own small life.
import type { Snapshot } from "../engine/types";

export type Box = [x: number, y: number, w: number, h: number];
export interface Layer {
  /** How far away: 0 moves with the camera's subject, 0.4 is the sky, below 0 is in front. */
  far: number;
  node: SVGGElement;
}
export interface Place {
  x: number;
  y: number;
  scale: number;
  /** Which layer of `layers` it is drawn above. */
  above: number;
  /** Drawn only inside this shape: a window. */
  mask?: string;
  /** Things in front of the person: a table, a sill. */
  front?: SVGGElement;
  /** Turned the other way. */
  flip?: boolean;
}
export interface Setting {
  id: "platform" | "tunnel" | "evening";
  title: string;
  size: [number, number];
  layers: Layer[];
  places: Record<string, Place>;
  /** The way from the signal box to each person: a wire to a terminal in the scenery, and from
   * there on through the air to the phone. */
  wires: Record<string, { wire: string; air: string }>;
  box: { x: number; y: number };
  frames: Record<string, Box>;
  /** Its own life: a pure function of virtual time and what is so. */
  tick(t: number, s: Snapshot | undefined): void;
}

export const INK = "#2B1F4F";
export const p = (d: string, fill: string, w = 4, extra = "") =>
  `<path d="${d}" fill="${fill}" stroke="${INK}" stroke-width="${w}" stroke-linejoin="round" ${extra}/>`;
export const f = (d: string, fill: string, o = 1) => `<path d="${d}" fill="${fill}"${o < 1 ? ` opacity="${o}"` : ""}/>`;
export const l = (d: string, w = 4, c = INK, extra = "") =>
  `<path d="${d}" fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round" ${extra}/>`;
export const rect = (x: number, y: number, w: number, h: number, fill: string, o: { r?: number; w?: number; a?: number } = {}) =>
  `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${o.r ?? 0}" fill="${fill}"${o.w === 0 ? "" : ` stroke="${INK}" stroke-width="${o.w ?? 4}"`}${o.a === undefined ? "" : ` opacity="${o.a}"`}/>`;
export const dot = (x: number, y: number, r: number, fill: string, w = 0) =>
  `<circle cx="${x}" cy="${y}" r="${r}" fill="${fill}"${w ? ` stroke="${INK}" stroke-width="${w}"` : ""}/>`;
export const times = (n: number, draw: (i: number) => string) => Array.from({ length: n }, (_, i) => draw(i)).join("");
export const at = (x: number, y: number, inner: string, extra = "") => `<g transform="translate(${x} ${y})" ${extra}>${inner}</g>`;
export const word = (x: number, y: number, size: number, fill: string, s: string, extra = "") =>
  `<text x="${x}" y="${y}" font-size="${size}" fill="${fill}" font-weight="700" text-anchor="middle" ${extra}>${s}</text>`;

/** The station clock, its hands moved by the run's own time. */
export const clockFace = (r: number, paper = "#FFF6E4") =>
  dot(0, 0, r, "#4B3FA8", 6) + dot(0, 0, r - 15, paper, 4) +
  times(12, (i) => `<path d="M0 ${-(r - 22)}V${-(r - (i % 3 ? 30 : 38))}" stroke="${INK}" stroke-width="${i % 3 ? 3 : 6}" stroke-linecap="round" transform="rotate(${i * 30})"/>`) +
  `<path data-hand="h" d="M0 8V${-r * 0.42}" stroke="${INK}" stroke-width="8" stroke-linecap="round"/>` +
  `<path data-hand="m" d="M0 10V${-r * 0.62}" stroke="${INK}" stroke-width="6" stroke-linecap="round"/>` +
  `<path data-hand="s" d="M0 14V${-r * 0.66}" stroke="#C2552D" stroke-width="3" stroke-linecap="round"/>` + dot(0, 0, 6, INK);
export function setClock(node: SVGGElement, t: number) {
  const seconds = 17 * 3600 + 36 * 60 + t / 1000;
  const turn = (sel: string, deg: number) => node.querySelector(`[data-hand="${sel}"]`)?.setAttribute("transform", `rotate(${deg.toFixed(1)})`);
  turn("h", (seconds / 43200) * 360);
  turn("m", (seconds / 3600) * 360);
  turn("s", Math.floor(seconds % 60) * 6);
}

/** The signal box: where Songbird's service sits in the picture. Seven pigeonholes for what waits
 * for a device, and one paper roll per group. `state` fills them from the run. */
export const signalBox = () =>
  f("M-196 150H196L206 164H-206Z", "#1D1438", 0.25) +
  p("M-190-86H190V140H-190Z", "#E9D3AE") + f("M60-86H190V140H60Z", "#C9A679", 0.65) +
  times(8, (i) => l(`M-190 ${-58 + i * 28}H190`, 2, "#B58F63")) +
  p("M-222-84L0-164 222-84 206-66H-206Z", "#4B3FA8", 5) + f("M0-164 222-84 206-66H40Z", "#2F2776", 0.75) + l("M-206-76H206", 3, "#7F72D8") +
  p("M96-138V-186H124V-126Z", "#8F3626") + rect(90, -196, 40, 12, "#C2552D", { r: 3 }) +
  rect(-172, -48, 226, 118, "#2B1F4F", { r: 6 }) +
  times(7, (i) => rect(-164 + (i % 4) * 54, -40 + Math.floor(i / 4) * 54, 48, 48, "#4A3A78", { r: 4, w: 3 }) + `<g data-hole="${i}" transform="translate(${-140 + (i % 4) * 54} ${-16 + Math.floor(i / 4) * 54})"></g>`) +
  rect(-2, 14, 48, 48, "#4A3A78", { r: 4, w: 3 }) + `<g transform="translate(22 38)" fill="none" stroke="#FFFFFF" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><path transform="translate(-13 -13) scale(1.08)" stroke-width="2.200" d="M12.670 19a2 2 0 0 0 1.420-.590l6.300-6.310a6 6 0 0 0-8.490-8.490L5.600 9.920A2 2 0 0 0 5 11.340V19zM16 8 2 22M17.500 15H9"/></g>` +
  rect(74, -48, 98, 132, "#FFF6E4", { r: 6 }) + `<g data-roll=""></g>` +
  p("M66-60H180V-40H66Z", "#8F3626") + dot(66, -50, 10, "#C2552D", 4) + dot(180, -50, 10, "#C2552D", 4) +
  rect(-182, 84, 364, 14, "#8F3626", { r: 4 }) + l("M-150 98V140M-90 98V140M-30 98V140M30 98V140M90 98V140M150 98V140", 5, "#8F3626");

/** Where a wire ends: a small bell-shaped insulator. */
export const terminal = (x: number, y: number) =>
  at(x, y, p("M-13-6H13L18 14H-18Z", "#A98ABB", 4) + dot(0, -8, 8, "#F2C35B", 4) + l("M-10 20H10", 5));

/** A folded violet letter: what a message is once it leaves its device. */
export const letter = (o = 1) =>
  `<g opacity="${o}"><path d="M-17-11H17V12H-17Z" fill="#8D7FE8" stroke="${INK}" stroke-width="3" stroke-linejoin="round"/><path d="M-17-11 0 3 17-11" fill="#B9AEFF" stroke="${INK}" stroke-width="3" stroke-linejoin="round"/></g>`;
