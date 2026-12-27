// The people on the home page: the station's four friends, close up. They do here what they do in
// the simulator, by a clock of the page's own; nothing on this part of the page is a run.
import { Cues, CLIPS, poseOf, type ClipName } from "../stage/clips";
import { figure } from "../stage/people";
import { el, g } from "../stage/svg";

const calm = matchMedia("(prefers-reduced-motion: reduce)");
/** Calls `draw` about 24 times a second while `at` can be seen, with the ms since it first was. */
export function whileSeen(at: Element, draw: (t: number) => void) {
  let seen = false, on = false, t = 0, last = 0;
  const go = (now: number) => {
    if (!seen || document.hidden || !at.isConnected) {
      on = false;
      return;
    }
    if (now - last > 40) {
      // A gap is a pause, not time that passed.
      t += Math.min(now - last, 120);
      last = now;
      draw(t);
    }
    requestAnimationFrame(go);
  };
  const start = () => {
    if (on || calm.matches) return;
    on = true;
    last = performance.now();
    requestAnimationFrame(go);
  };
  draw(0);
  new IntersectionObserver(([e]) => {
    seen = e?.isIntersecting ?? false;
    if (seen) start();
  }).observe(at);
  document.addEventListener("visibilitychange", () => seen && start());
}

const PLACE: Record<string, { x: number; scale: number; flip?: boolean }> = {
  mara: { x: 126, scale: 1.27 }, lia: { x: 374, scale: 1.22 }, sami: { x: 626, scale: 1.3, flip: true }, noa: { x: 870, scale: 1.2, flip: true },
};
/** The four of them; on a phone the first two, near enough to see their faces. */
const FOUR = "0 -300 1000 930", TWO = "0 22 500 608";
const small = matchMedia("(max-width: 600px)");
/** Who writes when, in ms of a turn. */
const TURN = 17_000;
const SAYS: [who: string, at: number][] = [["mara", 700], ["lia", 3_600], ["sami", 6_600], ["noa", 9_800]];
const EDGE = 640;

export function friends(at: HTMLElement) {
  const say = new Map([...at.querySelectorAll<HTMLElement>(".say")].map((x) => [x.dataset.by ?? "", x]));
  const people = Object.entries(PLACE).map(([who, p]) => {
    const f = figure(who);
    return { who, f, node: g({ transform: `translate(${p.x} ${EDGE}) scale(${p.flip ? -p.scale : p.scale} ${p.scale})` }, f.node) };
  });
  const back = g({});
  // The station's arches and its evening sun, in flat shapes.
  const arch = (x: number) => `<path d="M${x} 640V190a205 205 0 0 1 410 0V640" fill="none" stroke="#8A5E9C" stroke-width="15"/><path d="M${x + 26} 640V194a179 179 0 0 1 358 0V640" fill="none" stroke="#C98BA0" stroke-width="5"/>`;
  back.innerHTML = `<circle cx="500" cy="330" r="330" fill="#FAD9A2"/><circle cx="500" cy="330" r="226" fill="#FFF0C8"/>${arch(295)}${arch(705)}`;
  const svg = el("svg", { preserveAspectRatio: "xMidYMax slice", "aria-hidden": "true" }, back, ...people.map((p) => p.node));
  const frame = () => svg.setAttribute("viewBox", small.matches ? TWO : FOUR);
  small.addEventListener("change", frame);
  frame();
  at.prepend(svg);
  whileSeen(at, (t) => {
    const cues = new Cues(), now = calm.matches ? TURN - 1_500 : t % TURN;
    for (const [n, { who }] of people.entries()) {
      const mine: [number, ClipName][] = SAYS.map(([by, when]) => (by === who ? [when, "send"] : [when + 420 + n * 90, "notice"]));
      cues.show(who, ...mine.map(([when, clip]) => ({ at: when, clip: CLIPS[clip], device: `${who}.phone` })));
    }
    for (const { who, f } of people) {
      const p = poseOf(who, now, cues, { still: calm.matches, away: false });
      // Close up, the light of a phone would hide the face it falls on.
      f.pose({ ...p, glow: p.glow * .15, mouth: Math.max(p.mouth, .5) + .15, browTilt: Math.min(p.browTilt, .1) });
    }
    for (const [who, when] of SAYS) say.get(who)?.classList.toggle("on", now > when + 160 && now < TURN - 700);
  });
}
