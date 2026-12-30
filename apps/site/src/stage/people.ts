// The four friends as jointed drawings. A figure is made once; `pose` moves its joints. All arms
// reach by two-bone solving, so a hand stays on the phone whatever the pose does.
import { INK, clamp, draw, el, g, r1, reach } from "./svg";

export interface Pose {
  /** Whole body, degrees and units. */
  lean: number; rise: number;
  /** Head: tilt in degrees, turn −1…1, drop in units. */
  tilt: number; turn: number; drop: number;
  gazeX: number; gazeY: number; lid: number; brow: number; browTilt: number;
  /** −1 worried … 1 smiling; and how open. */
  mouth: number; open: number;
  phoneX: number; phoneY: number; phoneRot: number;
  /** 0 lifted … 1 pressed on the glass. */
  thumb: number;
  /** Light of the screen on the figure. */
  glow: number;
  /** The other hand. */
  otherX: number; otherY: number;
}
export const REST: Pose = {
  lean: 0, rise: 0, tilt: 5, turn: 0.35, drop: 2, gazeX: 0.35, gazeY: 0.8, lid: 0.26, brow: 0.25, browTilt: 0,
  mouth: 0.4, open: 0, phoneX: 14, phoneY: -112, phoneRot: -6, thumb: 0.15, glow: 0.35, otherX: -62, otherY: -20,
};

interface Look {
  skin: string; shade: string; lip: string; hair: string; hairLit: string;
  top: string; topShade: string; topLit: string; sleeve: string;
  /** Drawn behind the body, behind the face, and over it. */
  behind: string; hairBack: string; hairFront: string; torso: string; collar: string; extra: string;
  brow: string; cheek: string; phone: "ios" | "android"; case: string; base: Partial<Pose>;
}

const TORSO = "M-64-168C-46-186-22-190 0-190S46-186 64-168C74-120 72-60 66 6H-66C-72-60-74-120-64-168Z";
const HEAD = "M0-52C28-52 43-32 42-4 41 26 22 52 0 52S-41 26-42-4C-43-32-28-52 0-52Z";
const line = (d: string, w = 3, c = INK) =>
  `<path d="${d}" fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"/>`;
const shape = (d: string, fill: string, w = 4) =>
  `<path d="${d}" fill="${fill}" stroke="${INK}" stroke-width="${w}" stroke-linejoin="round"/>`;
const plain = (d: string, fill: string, o = 1) => `<path d="${d}" fill="${fill}"${o < 1 ? ` opacity="${o}"` : ""}/>`;

export const LOOKS: Record<string, Look> = {
  // Rust jacket, dark bob with a fringe, violet scarf.
  mara: {
    skin: "#E9B48E", shade: "#C98766", lip: "#A4473F", hair: "#2E2140", hairLit: "#5A4378", brow: "#2E2140", cheek: "#E0826A",
    top: "#C2552D", topShade: "#8F3626", topLit: "#E27C45", sleeve: "#B84E2A", phone: "ios", case: "#EFE7DA",
    behind: "",
    hairBack: shape("M-50-6C-58-52-30-72 2-70 40-68 58-40 52 4 52 34 48 50 40 62 20 58-20 58-40 62-50 50-52 24-50-6Z", "#2E2140"),
    hairFront: shape("M-46 6C-50-36-30-62 4-62 38-61 52-34 47 8 43-4 41-14 40-22 26-16 8-18-6-26-14-16-30-12-39-14-41-6-43 0-46 6Z", "#2E2140") +
      line("M-30-46C-16-54 4-56 20-50", 4, "#5A4378") + line("M-34-30C-20-26-10-30-4-38", 3, "#5A4378"),
    torso: plain("M10-190C40-188 62-176 66-160 74-120 72-60 66 6H22C34-60 30-130 10-190Z", "#8F3626", 0.75) +
      plain("M-58-160C-50-172-38-178-26-180-34-120-38-60-34 6H-60C-66-60-68-116-58-160Z", "#E27C45", 0.55) +
      line("M2-168C6-110 6-50 2 6", 3) + `<g fill="#F2C35B" stroke="${INK}" stroke-width="2"><circle cx="-7" cy="-112" r="4"/><circle cx="-7" cy="-76" r="4"/><circle cx="-7" cy="-40" r="4"/></g>` +
      line("M-50-48H-26M28-48H52", 3),
    collar: shape("M-42-186C-30-204-14-208 0-206S32-204 44-186C46-172 30-160 4-158-24-158-44-170-42-186Z", "#4B3FA8") +
      plain("M8-206C30-204 44-194 44-182 40-168 24-162 12-160 26-174 24-192 8-206Z", "#2F2776", 0.8) +
      shape("M-14-166C-8-140-14-112-24-92L-2-96C6-118 8-146 4-166Z", "#4B3FA8") + line("M-20-100-4-103", 2.5, "#A99CF2") + line("M-18-112-1-115", 2.5, "#A99CF2"),
    extra: "", base: { otherX: -66, otherY: -8 },
  },
  // Curly copper hair, mustard jumper, teal windbreaker.
  lia: {
    skin: "#F3CBAE", shade: "#D79A7C", lip: "#B4524A", hair: "#B4522A", hairLit: "#E08A4A", brow: "#8A3B20", cheek: "#EE9A84",
    top: "#2F7C86", topShade: "#1C5363", topLit: "#58AEB0", sleeve: "#2C7580", phone: "android", case: "#F2C35B",
    behind: "",
    hairBack: shape("M-44-34C-62-30-70-10-60 6-72 18-66 40-50 44-46 62-26 66-14 56H18C32 68 52 60 54 42 70 36 70 14 58 4 68-14 60-32 44-34 40-60 14-72-4-64-24-70-42-56-44-34Z", "#B4522A"),
    hairFront: shape("M-46 2C-60-8-54-34-40-36-40-56-20-66-4-58 12-68 36-58 38-40 54-36 56-12 45 0 42-8 40-14 36-18 28-10 16-14 14-24 6-14-8-14-12-24-20-14-32-14-36-18-42-12-44-6-46 2Z", "#B4522A") +
      line("M-30-42C-24-50-14-50-10-44M6-48C14-54 24-50 26-42", 4, "#E08A4A") + line("M-44-22C-40-28-34-28-30-24", 3, "#E08A4A"),
    torso: plain("M10-190C40-188 62-176 66-160 74-120 72-60 66 6H20C34-60 30-130 10-190Z", "#1C5363", 0.75) +
      plain("M-22-184C-12-150-12-60-20 6H20C14-60 14-150 22-184 8-176-10-176-22-184Z", "#E0A63A") + plain("M4-178C16-150 14-60 20 6H4Z", "#B47A22", 0.6) +
      line("M-24-186C-13-150-13-60-21 6M24-186C15-150 15-60 21 6") +
      line("M-9-120H9M-10-96H10M-10-72H10M-11-48H11", 2, "#B47A22"),
    collar: shape("M-40-182C-34-200-22-204-14-200-14-184-20-170-28-160-36-166-42-172-40-182Z", "#3C919A") + shape("M40-182C34-200 22-204 14-200 14-184 20-170 28-160 36-166 42-172 40-182Z", "#246B78"),
    extra: "", base: { otherX: -74, otherY: -46, tilt: 7 },
  },
  // Tall flat-top, beard, forest cardigan over a cream tee.
  sami: {
    skin: "#8C5A3C", shade: "#643B2B", lip: "#6A2E2C", hair: "#1E1830", hairLit: "#463B60", brow: "#1E1830", cheek: "#A4583F",
    top: "#3F6B4E", topShade: "#264A3C", topLit: "#6C9A6C", sleeve: "#3A6549", phone: "android", case: "#2B2838",
    behind: "",
    hairBack: "",
    hairFront: shape("M-45-6C-52-30-50-58-40-76-20-88 22-88 40-76 50-58 50-30 45-6 40-12 38-26 36-34 14-40-14-40-36-34-38-26-40-12-45-6Z", "#1E1830") +
      line("M-32-66C-14-74 10-75 28-68", 4, "#463B60") +
      shape("M-41 0C-40 30-28 56 0 57 28 56 40 30 41 0 36 14 30 20 20 21 8 14-8 14-20 21-30 20-36 14-41 0Z", "#1E1830", 3) + line("M-26 40C-14 50 12 51 24 41", 3, "#463B60"),
    torso: plain("M10-190C40-188 62-176 66-160 74-120 72-60 66 6H20C34-60 30-130 10-190Z", "#264A3C", 0.75) +
      plain("M-20-186C-16-140-16-60-22 6H22C16-60 16-140 20-186 6-172-8-172-20-186Z", "#EFE3CC") + plain("M4-178C16-140 14-60 20 6H4Z", "#CDB994", 0.6) +
      line("M-22-188C-17-140-17-60-23 6M22-188C17-140 17-60 23 6") + line("M-60-30H-30M30-30H60M-62-14H-28M28-14H62", 2.5, "#264A3C"),
    collar: plain("M-20-190C-10-172 10-172 20-190L14-198H-14Z", "#8C5A3C") + line("M-20-190C-10-172 10-172 20-190", 3),
    extra: "", base: { otherX: -84, otherY: -52, tilt: 4, mouth: 0.25 },
  },
  // Grey-white short crop, round glasses, plum knitted jumper.
  noa: {
    skin: "#E3B7A0", shade: "#BF8A78", lip: "#9C4750", hair: "#CFC6DC", hairLit: "#F4EFFA", brow: "#8C80A0", cheek: "#DD8F85",
    top: "#7C4A86", topShade: "#522E63", topLit: "#A874AE", sleeve: "#74437E", phone: "ios", case: "#A99CF2",
    behind: "",
    hairBack: shape("M-47-2C-54-44-34-68 2-67 38-68 55-42 48 0 46 14 40 22 36 26H-36C-42 20-46 12-47-2Z", "#CFC6DC"),
    hairFront: shape("M-45 0C-52-38-34-66 6-64 40-64 52-34 46 2 40-6 40-18 36-28 18-22-8-28-24-40-30-26-38-14-45 0Z", "#CFC6DC") +
      line("M-22-46C-6-36 16-32 32-36M-28-52C-12-60 14-58 28-50", 3, "#F4EFFA"),
    torso: plain("M10-190C40-188 62-176 66-160 74-120 72-60 66 6H22C34-60 30-130 10-190Z", "#522E63", 0.75) +
      plain("M-58-160C-50-172-38-178-26-180-34-120-38-60-34 6H-60C-66-60-68-116-58-160Z", "#A874AE", 0.5) +
      `<g stroke="#A874AE" stroke-width="3" fill="none" stroke-linecap="round" opacity=".8"><path d="M-44-128l10 8 10-8 10 8 10-8 10 8 10-8 10 8 10-8"/><path d="M-44-96l10 8 10-8 10 8 10-8 10 8 10-8 10 8 10-8"/><path d="M-44-64l10 8 10-8 10 8 10-8 10 8 10-8 10 8 10-8"/></g>`,
    collar: shape("M-26-190C-22-208 22-208 26-190 26-172-26-172-26-190Z", "#8A5594") + line("M-14-200V-184M0-203V-181M14-200V-184", 2.5, "#522E63"),
    extra: "glasses", base: { otherX: -60, otherY: -70, tilt: 6, mouth: 0.05 },
  },
};

export interface Figure {
  node: SVGGElement;
  pose(p: Pose): void;
  /** Where the phone is, in the figure's own units. */
  phone(): { x: number; y: number };
}

let clips = 0;

export function figure(who: string): Figure {
  const L = LOOKS[who] ?? (LOOKS.mara as Look);
  const id = `fig${++clips}`;
  const limb = (color: string) => {
    const back = el("path", { fill: "none", stroke: INK, "stroke-width": 43, "stroke-linecap": "round", "stroke-linejoin": "round" });
    const fill = el("path", { fill: "none", stroke: color, "stroke-width": 35, "stroke-linecap": "round", "stroke-linejoin": "round" });
    const lit = el("path", { fill: "none", stroke: L.topLit, "stroke-width": 5, "stroke-linecap": "round", opacity: 0.6 });
    return { back, fill, lit, node: g({}, back, fill, lit) };
  };
  const far = limb(L.topShade), near = limb(L.sleeve);
  const cuffs = { far: el("path", {}), near: el("path", {}) };
  for (const c of Object.values(cuffs)) for (const [k, v] of Object.entries({ fill: "none", stroke: L.topShade, "stroke-width": 37, "stroke-linecap": "butt" })) c.setAttribute(k, String(v));

  const torso = draw(
    `<clipPath id="${id}t"><path d="${TORSO}"/></clipPath><path d="${TORSO}" fill="${L.top}"/><g clip-path="url(#${id}t)">${L.torso}</g>` +
    `<path d="${TORSO}" fill="none" stroke="${INK}" stroke-width="5" stroke-linejoin="round"/>`);
  const neck = draw(shape("M-17-214V-184C-10-172 10-172 17-184V-214Z", L.skin) + plain("M-15-206C-4-196 10-196 15-206V-186C8-178-8-180-15-194Z", L.shade, 0.9));
  const collar = draw(L.collar);

  // The face is drawn looking straight ahead; `turn` slides what is on it.
  const eyes = [-1, 1].map((side) => {
    const pupil = el("ellipse", { cx: 0, cy: 0, rx: 5, ry: 7, fill: INK });
    const spark = el("circle", { cx: 1.6, cy: -2.4, r: 1.6, fill: "#fff" });
    const lidFill = el("path", { fill: L.skin });
    const lash = el("path", { fill: "none", stroke: INK, "stroke-width": 3.4, "stroke-linecap": "round" });
    const white = el("ellipse", { cx: 0, cy: 0, rx: 8.6, ry: 8, fill: "#FFFDF8" });
    const node = g({}, white, g({ "data-part": "pupil" }, pupil, spark), lidFill, lash);
    return { side, node, pupil: g({}), lidFill, lash, both: node.children[1] as SVGGElement };
  });
  const brows = [-1, 1].map(() => el("path", { fill: "none", stroke: L.brow, "stroke-width": 4.6, "stroke-linecap": "round" }));
  const nose = el("path", { d: "M0 4C5 10 6 14 0 16", fill: "none", stroke: L.shade, "stroke-width": 3.4, "stroke-linecap": "round" });
  const mouth = el("path", { fill: "#6B2430", stroke: L.lip, "stroke-width": 3.6, "stroke-linecap": "round", "stroke-linejoin": "round" });
  const cheeks = draw(`<ellipse cx="-25" cy="16" rx="8" ry="5" fill="${L.cheek}" opacity=".45"/><ellipse cx="25" cy="16" rx="8" ry="5" fill="${L.cheek}" opacity=".45"/>`);
  const glasses = L.extra === "glasses"
    ? draw(`<g fill="#fff" fill-opacity=".22" stroke="${INK}" stroke-width="3.4"><circle cx="-18" cy="0" r="15"/><circle cx="18" cy="0" r="15"/><path d="M-3-2C-1-4 1-4 3-2M-33-3-42-6M33-3 42-6" fill="none"/></g>`)
    : null;
  const features = g({}, cheeks, eyes[0]!.node, eyes[1]!.node, nose, mouth, brows[0]!, brows[1]!, glasses);
  const lamp = el("path", { d: "M44 2C42 30 22 52 0 52-14 52-26 42-34 28-14 34 18 22 44 2Z", fill: "#DCD6FF" });
  const ear = draw(shape("M-42-2C-52-6-54 12-44 16", L.skin, 3.4));
  const headFill = draw(
    `<clipPath id="${id}h"><path d="${HEAD}"/></clipPath><path d="${HEAD}" fill="${L.skin}" stroke="${INK}" stroke-width="4.4"/>` +
    `<g clip-path="url(#${id}h)"><path d="M14-52C32-30 32 20 6 54H46V-52Z" fill="${L.shade}" opacity=".55"/></g>`);
  const lampHold = g({ "clip-path": `url(#${id}h)` }, lamp);
  const hairBack = draw(L.hairBack);
  const head = g({}, hairBack, ear, headFill, lampHold, features, draw(L.hairFront));

  // The phone from behind: fingers wrap over its back, the thumb comes round the edge.
  const camera = L.phone === "ios"
    ? `<rect x="-17" y="-37" width="21" height="21" rx="6" fill="#0003" stroke="${INK}" stroke-width="2"/><circle cx="-11" cy="-31" r="3.6" fill="${INK}"/><circle cx="-2" cy="-22" r="3.6" fill="${INK}"/>`
    : `<rect x="-17" y="-36" width="34" height="11" rx="5.5" fill="${INK}"/><circle cx="-10" cy="-30.500" r="3" fill="#8C80A0"/><circle cx="0" cy="-30.500" r="3" fill="#8C80A0"/>`;
  const thumb = el("path", { fill: "none", stroke: L.skin, "stroke-width": 9, "stroke-linecap": "round", "stroke-linejoin": "round" });
  const thumbInk = el("path", { fill: "none", stroke: INK, "stroke-width": 14, "stroke-linecap": "round", "stroke-linejoin": "round" });
  const halo = el("path", { d: "M-22-36-70-104-34-122 10-118 22-36Z", fill: `url(#${id}l)` });
  const beam = draw(`<linearGradient id="${id}l" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="#E9E4FF" stop-opacity=".9"/><stop offset="1" stop-color="#E9E4FF" stop-opacity="0"/></linearGradient>`);
  const palm = draw(shape("M-20 46C-30 30-30 10-22 0L24-2C34 12 34 36 22 50Z", L.skin, 4));
  const shell = draw(`<rect x="-24" y="-44" width="48" height="90" rx="10" fill="${L.case}" stroke="${INK}" stroke-width="4"/><path d="M12-42H16C20-42 22-40 22-36V38C22 42 20 44 16 44H8Z" fill="#0002"/>${camera}`);
  const fingers = draw([0, 1, 2, 3].map((i) =>
    `<path d="M26 ${-6 + i * 13}C14 ${-10 + i * 13} 0 ${-9 + i * 13}-8 ${-5 + i * 12.6}" fill="none" stroke="${INK}" stroke-width="15" stroke-linecap="round"/>`).join("") +
    [0, 1, 2, 3].map((i) =>
      `<path d="M26 ${-6 + i * 13}C14 ${-10 + i * 13} 0 ${-9 + i * 13}-8 ${-5 + i * 12.6}" fill="none" stroke="${L.skin}" stroke-width="10" stroke-linecap="round"/>`).join("") +
    `<path d="M22-2C30 10 30 36 20 48" fill="none" stroke="${L.shade}" stroke-width="5" stroke-linecap="round" opacity=".7"/>`);
  const phone = g({ "data-phone": "" }, beam, halo, palm, thumbInk, thumb, shell, fingers);
  const otherHand = draw(shape("M-13-12C-16 4-10 18 2 19 14 18 17 4 12-12Z", L.skin, 4) + line("M-3 17V6M5 16V6", 2.4, L.shade));

  const body = g({}, far.node, cuffs.far, otherHand, torso, neck, collar, head, near.node, cuffs.near, phone);
  const node = g({ class: "figure", "data-who": who }, body);
  let at = { x: 0, y: 0 };

  function pose(p: Pose) {
    body.setAttribute("transform", `translate(0 ${r1(-p.rise)}) rotate(${r1(p.lean)})`);
    head.setAttribute("transform", `translate(${r1(p.turn * 4)} ${r1(-252 + p.drop)}) rotate(${r1(p.tilt)} 0 44)`);
    const x = p.turn * 9;
    features.setAttribute("transform", `translate(${r1(x)} ${r1(p.gazeY * 2)})`);
    ear.setAttribute("transform", `translate(${r1(-p.turn * 3)} 0)`);
    for (const e of eyes) {
      const w = 1 - Math.max(0, p.turn * e.side) * 0.18;
      e.node.setAttribute("transform", `translate(${e.side * 18} 0) scale(${r1(w * 100) / 100} 1)`);
      e.both.setAttribute("transform", `translate(${r1(p.gazeX * 3)} ${r1(p.gazeY * 2.6)})`);
      const y = -9 + clamp(p.lid) * 15;
      e.lidFill.setAttribute("d", `M-10-10H10V${r1(y - 1)}Q0 ${r1(y + 3)}-10 ${r1(y - 1)}Z`);
      e.lash.setAttribute("d", `M-9.500 ${r1(y)}Q0 ${r1(y + 3.4 * (p.lid > 0.55 ? 1 : 0.2) - 1.6)} 9.500 ${r1(y)}`);
    }
    brows.forEach((b, i) => {
      const s = i ? 1 : -1, by = -18 - p.brow * 6;
      b.setAttribute("d", `M${s * 27} ${r1(by + 2 + p.browTilt * 2)}Q${s * 18} ${r1(by - 3)} ${s * 9} ${r1(by - p.browTilt * 5)}`);
    });
    const m = p.mouth, o = p.open * 9;
    mouth.setAttribute("d", `M-11 ${r1(29 - m * 2)}Q0 ${r1(29 + m * 7)} 11 ${r1(29 - m * 2)}${o > 0.4 ? `Q0 ${r1(29 + m * 7 + o * 2)}-11 ${r1(29 - m * 2)}Z` : ""}`);
    mouth.setAttribute("fill-opacity", o > 0.4 ? "1" : "0");

    const n = reach(54, -148, p.phoneX + 14, p.phoneY + 42, 80, 82, -1);
    near.back.setAttribute("d", `M54-148L${r1(n.ex)} ${r1(n.ey)} ${r1(n.hx)} ${r1(n.hy)}`);
    near.fill.setAttribute("d", near.back.getAttribute("d")!);
    near.lit.setAttribute("d", `M60-150L${r1(n.ex + 9)} ${r1(n.ey - 8)}`);
    const ux = n.hx - n.ex, uy = n.hy - n.ey, ul = Math.hypot(ux, uy) || 1;
    cuffs.near.setAttribute("d", `M${r1(n.hx - (ux / ul) * 8)} ${r1(n.hy - (uy / ul) * 8)}l${r1((ux / ul) * 9)} ${r1((uy / ul) * 9)}`);
    phone.setAttribute("transform", `translate(${r1(n.hx - 14)} ${r1(n.hy - 42)}) rotate(${r1(p.phoneRot)} 14 42)`);
    at = { x: n.hx - 14, y: n.hy - 42 - p.rise };
    const ty = -10 + p.thumb * 12, tx = -31 + p.thumb * 5;
    const d = `M-18 34C-32 24-36 8 ${r1(tx)} ${r1(ty)}`;
    thumb.setAttribute("d", d);
    thumbInk.setAttribute("d", d);
    halo.setAttribute("opacity", String(Math.round(clamp(p.glow) * 55) / 100));
    lamp.setAttribute("opacity", String(Math.round(clamp(p.glow) * 60) / 100));

    const o2 = reach(-56, -150, p.otherX, p.otherY, 82, 78, 1);
    far.back.setAttribute("d", `M-54-150L${r1(o2.ex)} ${r1(o2.ey)} ${r1(o2.hx)} ${r1(o2.hy)}`);
    far.fill.setAttribute("d", far.back.getAttribute("d")!);
    far.lit.setAttribute("d", "");
    const vx = o2.hx - o2.ex, vy = o2.hy - o2.ey, vl = Math.hypot(vx, vy) || 1;
    cuffs.far.setAttribute("d", `M${r1(o2.hx - (vx / vl) * 6)} ${r1(o2.hy - (vy / vl) * 6)}l${r1((vx / vl) * 10)} ${r1((vy / vl) * 10)}`);
    otherHand.setAttribute("transform", `translate(${r1(o2.hx + (vx / vl) * 20)} ${r1(o2.hy + (vy / vl) * 20)}) rotate(${r1((Math.atan2(vy, vx) * 180) / Math.PI - 90)})`);
  }
  pose({ ...REST, ...L.base });
  return { node, pose, phone: () => at };
}
