import "./styles/tokens.css";
import "./styles/stage.css";
import { Run } from "./engine/run";
import { Stage } from "./stage/stage";
import { platform } from "./stage/platform";
import { tunnel } from "./stage/tunnel";
import { evening } from "./stage/evening";
import { el } from "./stage/svg";
import { figure } from "./stage/people";
import { CLIPS, Cues, poseOf, type ClipName } from "./stage/clips";
document.body.style.cssText = "margin:0;--font:system-ui";
const root = document.querySelector("#gallery") as HTMLElement;
const q = new URLSearchParams(location.search);
if (q.has("stage")) {
  const s = new Stage(q.has("still"));
  s.node.style.cssText = "width:100vw;height:100vh";
  root.append(s.node);
  s.use(({ platform, tunnel, evening }[q.get("set") ?? "platform"] ?? platform)());
  s.look(q.get("stage") || "all");
  const run = new Run();
  run.onChange = (e, r) => run.snapshot && s.sync(run.snapshot, e, r);
  run.onFrame = (t) => s.frame(t);
  void run.start("platform-six", "7").then(() => run.play());
  Object.assign(window, { run, stage: s });
} else {
  // Every pose and clip, on all four, at any moment of it: alone, or cut short by another one.
  const DEVICE: Record<string, string> = { mara: "mara.phone", lia: "lia.phone", sami: "sami.phone", noa: "noa.phone" };
  const BEGIN = 1_000;
  const figures = Object.keys(DEVICE).map((who) => ({ who, f: figure(who) }));
  const field = (name: string, input: HTMLElement) => {
    const l = document.createElement("label");
    l.append(`${name} `, input);
    l.style.cssText = "display:flex;gap:8px;align-items:center";
    return l;
  };
  const choice = (names: string[]) => {
    const x = document.createElement("select");
    x.append(...names.map((n) => new Option(n)));
    return x;
  };
  const range = (max: number) => Object.assign(document.createElement("input"), { type: "range", min: "0", max: String(max), step: "10", value: "0" });
  const box = () => Object.assign(document.createElement("input"), { type: "checkbox" });
  const clip = choice(["(waiting)", "(no signal)", "(put away)", ...Object.keys(CLIPS)]), second = choice(["(nothing)", ...Object.keys(CLIPS)]);
  const at = range(6_000), cut = range(2_500), still = box(), play = box(), speed = choice(["1", "0.25", "0.1"]);
  const said = document.createElement("output");
  play.checked = !q.has("still");
  cut.value = "400";
  if (q.has("clip")) clip.value = q.get("clip")!;
  if (q.has("at")) { at.value = q.get("at")!; play.checked = false; }
  const draw = () => {
    const t = BEGIN + Number(at.value), first = CLIPS[clip.value as ClipName], other = CLIPS[second.value as ClipName];
    for (const { who, f } of figures) {
      const cues = new Cues();
      cues.show(who, first && { at: BEGIN, clip: first, device: DEVICE[who]! }, other && { at: BEGIN + Number(cut.value), clip: other, device: DEVICE[who]! });
      f.pose(poseOf(who, t, cues, { still: still.checked, offline: clip.value === "(no signal)" ? BEGIN : undefined, away: clip.value === "(put away)" }));
    }
    said.value = `${at.value} ms${first ? ` · contact at ${first.contact}, ends at ${first.ms}, priority ${first.priority}` : ""}`;
  };
  const bar = document.createElement("form");
  bar.style.cssText = "display:flex;flex-wrap:wrap;gap:12px 20px;padding:16px;font:16px system-ui;background:#fff";
  bar.append(field("Clip", clip), field("Moment", at), field("Cut short by", second), field("after, ms", cut), field("Play", play), field("Speed", speed), field("Reduced motion", still), said);
  bar.addEventListener("input", draw);
  const row = document.createElement("div");
  row.style.cssText = "background:#F0D9C0;display:grid;grid-template-columns:repeat(auto-fit,minmax(300px,1fr))";
  row.append(...figures.map(({ f }) => el("svg", { viewBox: "-170 -350 340 380", style: "width:100%" }, f.node)));
  root.append(bar, row);
  let last = performance.now();
  const step = (now: number) => {
    if (play.checked) {
      at.value = String((Number(at.value) + Math.round(((now - last) * Number(speed.value)) / 10) * 10) % 6_000);
      draw();
    }
    last = now;
    requestAnimationFrame(step);
  };
  draw();
  requestAnimationFrame(step);
}
