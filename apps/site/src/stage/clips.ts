// What a person does about what happens. Every clip is a drawn-out sentence: anticipation,
// contact, follow-through, rest. A pose is worked out from virtual time and the recorded events
// alone, so pausing holds it, going back rebuilds it, and nothing here can cause or delay
// anything in the run.
import type { SimEvent } from "../engine/types";
import { personOf } from "../story/cast";
import { LOOKS, REST, type Pose } from "./people";
import { clamp, dice } from "./svg";

type Key = [ms: number, value: number];
type Tracks = Partial<Record<keyof Pose, Key[]>>;
export interface Clip {
  name: string;
  ms: number;
  /** When the picture says what the event says: the thumb on the glass, the eyes on the phone. */
  contact: number;
  /** A higher one plays over a lower one. */
  priority: number;
  /** Offsets from the pose underneath, as [ms, amount] keys: they begin and end at nothing. */
  tracks: Tracks;
  /** With reduced motion the figure is held here, in its settled reading, for this long. */
  still: { at: number; ms: number };
}
const clip = (name: string, ms: number, contact: number, priority: number, tracks: Tracks, still = contact): Clip =>
  ({ name, ms, contact, priority, tracks, still: { at: still, ms: Math.min(ms, 900) } });

export const CLIPS = {
  send: clip("send", 620, 70, 5, {
    thumb: [[0, 0], [40, -0.35], [70, 0.85], [130, 0.85], [210, -0.25], [320, 0], [620, 0]],
    phoneY: [[0, 0], [70, 3], [140, 4], [260, -3], [420, 0], [620, 0]],
    phoneRot: [[0, 0], [70, 2], [260, -2.5], [480, 0], [620, 0]],
    mouth: [[0, 0], [240, 0.3], [620, 0]], brow: [[0, 0], [260, 0.3], [620, 0]],
    drop: [[0, 0], [90, 3], [300, 0], [620, 0]],
  }),
  notice: clip("notice", 1700, 260, 4, {
    phoneY: [[0, 0], [90, 5], [260, -13], [900, -10], [1700, 0]],
    phoneRot: [[0, 0], [90, -4], [260, 5], [420, 2], [1700, 0]],
    glow: [[0, 0], [120, 0.65], [1100, 0.5], [1700, 0]],
    lid: [[0, 0], [130, 0.45], [220, -0.18], [1100, -0.12], [1700, 0]],
    tilt: [[0, 0], [260, 3], [1200, 3], [1700, 0]], drop: [[0, 0], [260, 4], [1300, 3], [1700, 0]],
    brow: [[0, 0], [260, 0.7], [1100, 0.4], [1700, 0]], mouth: [[0, 0], [420, 0.35], [1300, 0.35], [1700, 0]],
    otherY: [[0, 0], [300, -5], [1200, -4], [1700, 0]],
  }, 600),
  read: clip("read", 1500, 200, 4, {
    thumb: [[0, 0], [120, 0.6], [220, -0.2], [500, 0], [1500, 0]],
    gazeX: [[0, 0], [200, -0.6], [560, 0.6], [640, -0.6], [1000, 0.5], [1500, 0]],
    mouth: [[0, 0], [700, 0.1], [1000, 0.55], [1500, 0]], open: [[0, 0], [900, 0], [1050, 0.35], [1500, 0]],
    glow: [[0, 0], [160, 0.5], [1200, 0.4], [1500, 0]],
  }, 1050),
  lost: clip("lost", 2600, 420, 6, {
    phoneY: [[0, 0], [160, 6], [420, -20], [900, -26], [1500, -16], [2600, 0]],
    phoneRot: [[0, 0], [420, 9], [700, -7], [980, 8], [1300, 0], [2600, 0]],
    glow: [[0, 0], [420, -0.25], [2600, -0.2], [2600, 0]],
    brow: [[0, 0], [420, -0.4], [1900, -0.3], [2600, 0]], browTilt: [[0, 0], [420, 0.9], [1900, 0.7], [2600, 0]],
    mouth: [[0, 0], [420, -0.8], [1900, -0.6], [2600, 0]],
    tilt: [[0, 0], [420, -5], [1500, -3], [2600, 0]], lean: [[0, 0], [420, 2], [1500, 1], [2600, 0]],
  }, 900),
  back: clip("back", 1900, 300, 6, {
    phoneY: [[0, 0], [140, 7], [300, -14], [1000, -9], [1900, 0]],
    glow: [[0, 0], [260, 0.7], [1300, 0.5], [1900, 0]],
    rise: [[0, 0], [140, -4], [340, 7], [620, 0], [1900, 0]],
    brow: [[0, 0], [300, 1], [1200, 0.5], [1900, 0]], lid: [[0, 0], [260, -0.25], [1200, -0.15], [1900, 0]],
    mouth: [[0, 0], [360, 0.6], [1500, 0.5], [1900, 0]], open: [[0, 0], [360, 0.5], [800, 0.2], [1100, 0], [1900, 0]],
  }, 500),
  refused: clip("refused", 2100, 240, 5, {
    tilt: [[0, 0], [240, -7], [420, 5], [600, -4], [900, 0], [2100, 0]],
    browTilt: [[0, 0], [240, 1], [1600, 0.7], [2100, 0]], mouth: [[0, 0], [240, -1], [1600, -0.7], [2100, 0]],
    phoneY: [[0, 0], [240, 9], [1600, 5], [2100, 0]],
  }, 500),
  settled: clip("settled", 1500, 380, 3, {
    mouth: [[0, 0], [380, 0.6], [1100, 0.6], [1500, 0]], lid: [[0, 0], [380, 0.35], [760, 0.1], [1500, 0]],
    rise: [[0, 0], [380, 3], [900, 0], [1500, 0]], tilt: [[0, 0], [380, 3], [1500, 0]],
    phoneY: [[0, 0], [500, 7], [1500, 0]],
  }),
  ring: clip("ring", 2400, 160, 7, {
    phoneRot: [[0, 0], [80, 8], [160, -8], [240, 8], [320, -8], [400, 6], [520, 0], [1200, 0], [1280, 7], [1360, -7], [1440, 7], [1520, -6], [1640, 0], [2400, 0]],
    phoneY: [[0, 0], [400, -20], [2000, -20], [2400, 0]], glow: [[0, 0], [100, 0.65], [2200, 0.6], [2400, 0]],
    brow: [[0, 0], [260, 0.9], [2000, 0.6], [2400, 0]], lid: [[0, 0], [200, -0.25], [2000, -0.15], [2400, 0]],
  }, 400),
  answer: clip("answer", 1300, 180, 7, {
    thumb: [[0, 0], [100, -0.3], [180, 0.85], [300, 0], [1300, 0]],
    phoneY: [[0, 0], [180, 4], [620, -26], [1300, -26], [1300, 0]],
    mouth: [[0, 0], [500, 0.7], [1300, 0.4], [1300, 0]], open: [[0, 0], [620, 0.7], [900, 0.2], [1300, 0]],
    turn: [[0, 0], [620, -0.3], [1300, 0]],
  }, 700),
  hangup: clip("hangup", 1500, 200, 7, {
    thumb: [[0, 0], [200, 0.85], [340, 0], [1500, 0]], phoneY: [[0, 0], [200, 4], [700, 22], [1500, 0]],
    lid: [[0, 0], [700, 0.35], [900, 0], [1500, 0]], mouth: [[0, 0], [600, 0.2], [1500, 0]],
  }, 700),
} satisfies Record<string, Clip>;
export type ClipName = keyof typeof CLIPS;

/** What an event looks like, and on whom. One line per event the picture answers. */
export const ANSWERS: Partial<Record<string, (e: SimEvent) => ClipName | null>> = {
  submitted: () => "send",
  shown: (e) => (e.parents.length > 0 ? "notice" : null),
  opened: (e) => ((e.n ?? 0) > 0 ? "read" : null),
  route_down: () => "lost",
  route_up: () => "back",
  send_refused: (e) => (e.outcome === "waits" ? null : "refused"),
  status: (e) => (e.outcome === "read" || e.outcome === "delivered" ? "settled" : null),
  call_ringing: () => "ring",
  call_answered: () => "answer",
  call_ended: () => "hangup",
  media_stalled: () => "lost",
  media_resumed: () => "back",
};

export interface Cue { at: number; clip: Clip; device: string }

/** A cue sheet per person, kept in step with the run's events. */
export class Cues {
  #cues = new Map<string, Cue[]>();
  /** Whose message it was: its author has seen it already. */
  #author = new Map<string, string>();
  #down = new Map<string, number>();

  reset() {
    this.#cues.clear();
    this.#author.clear();
    this.#down.clear();
  }
  add(events: SimEvent[]) {
    for (const e of events) {
      const who = personOf(e.actor);
      if (e.kind === "submitted" && e.item) this.#author.set(e.item, who);
      if (e.kind === "route_down") this.#down.set(e.actor, e.t);
      if (e.kind === "route_up") this.#down.delete(e.actor);
      const name = ANSWERS[e.kind]?.(e);
      if (!name || (e.kind === "shown" && e.item && this.#author.get(e.item) === who)) continue;
      const list = this.#cues.get(who) ?? [];
      const last = list.at(-1);
      // A burst of the same news is one reaction, not a twitch for each.
      if (last && last.clip.name === name && e.t - last.at < last.clip.ms * 0.6) continue;
      list.push({ at: e.t, clip: CLIPS[name], device: e.actor });
      if (list.length > 64) list.shift();
      this.#cues.set(who, list);
    }
  }
  offlineSince(device: string) {
    return this.#down.get(device);
  }
  /** Puts these on, for the gallery. */
  show(who: string, ...cues: (Cue | undefined)[]) {
    this.#cues.set(who, cues.filter((c) => c !== undefined));
  }
  /** The clips a person is in at `t`. */
  at(who: string, t: number, still: boolean): Cue[] {
    return (this.#cues.get(who) ?? []).filter((c) => t >= c.at && t < c.at + (still ? c.clip.still.ms : c.clip.ms));
  }
}

function sample(keys: Key[], ms: number): number {
  for (let i = 1; i < keys.length; i++) {
    const [b, vb] = keys[i]!, [a, va] = keys[i - 1]!;
    if (ms <= b) {
      const t = b === a ? 1 : clamp((ms - a) / (b - a));
      return va + (vb - va) * (t * t * (3 - 2 * t));
    }
  }
  return keys.at(-1)?.[1] ?? 0;
}

/** Eyes close now and then, each person at moments of their own. */
function blink(who: number, t: number): number {
  const beat = 3_700 + who * 530;
  const n = Math.floor(t / beat);
  const at = n * beat + dice(who, n) * (beat - 400);
  const d = (t - at) / 170;
  return d > 0 && d < 1 ? Math.sin(d * Math.PI) : 0;
}

export function poseOf(who: string, t: number, cues: Cues, o: { still: boolean; offline?: number | undefined; away: boolean }): Pose {
  const p: Pose = { ...REST, ...LOOKS[who]?.base };
  const n = ["mara", "lia", "sami", "noa"].indexOf(who) + 1;
  if (!o.still) {
    const breath = Math.sin(t / (820 + n * 70) + n);
    p.rise += breath * 1.3;
    p.phoneY += breath * 0.7;
    p.otherY += breath;
    p.tilt += Math.sin(t / (2_900 + n * 310) + n * 2) * 1.2;
    p.lid = Math.max(p.lid, blink(n, t));
  }
  if (o.away) {
    // The phone is put away: down by the side, eyes up.
    p.phoneX = 40; p.phoneY = -34; p.phoneRot = 40; p.glow = 0; p.gazeY = 0; p.gazeX = -0.3; p.lid = Math.min(p.lid, 0.1) + (p.lid > 0.6 ? p.lid : 0); p.tilt = -2; p.turn = -0.2;
  } else if (o.offline !== undefined) {
    // Checked once; then out of the window until there is news.
    const since = t - o.offline;
    const out = o.still ? 1 : clamp((since - 2_400) / 900) * (0.72 + 0.28 * Math.sin(Math.max(0, since - 3_300) / 2_600));
    p.turn += (-0.95 - p.turn) * out;
    p.gazeX += (-0.9 - p.gazeX) * out;
    p.gazeY += (-0.1 - p.gazeY) * out;
    p.lid = Math.max(p.lid - 0.16 * out, 0);
    p.phoneY += 26 * out; p.phoneRot += 10 * out; p.glow *= 1 - out * 0.9; p.mouth -= 0.25 * out; p.tilt -= 7 * out;
  }
  const live = cues.at(who, t, o.still).sort((a, b) => a.clip.priority - b.clip.priority);
  for (const [i, c] of live.entries()) {
    // Something more urgent takes over; what it interrupts fades under it.
    const under = live.slice(i + 1).some((x) => x.clip.priority > c.clip.priority) ? 0.35 : 1;
    const ms = o.still ? c.clip.still.at : t - c.at;
    for (const [k, keys] of Object.entries(c.clip.tracks) as [keyof Pose, Key[]][]) p[k] += sample(keys, ms) * under;
  }
  return p;
}
