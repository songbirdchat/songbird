// One run in the page: the worker behind it, the clock that drives it, and what is known of it.
import type { Ask } from "./worker";
import type { Capabilities, Command, Report, Scenario, ServiceView, SimEvent, Snapshot } from "./types";

interface State {
  now: number;
  count: number;
  quiet: boolean;
  scripted: number;
  fresh: boolean;
  done: boolean;
  skipped?: number;
  events: SimEvent[];
  snapshot?: Snapshot;
  ok?: number;
  refused?: string;
}

export type Speed = 0.25 | 1 | 4 | 16;
/** Longest jump of virtual time in one frame, in real milliseconds: a page that was hidden goes on
 * from where it stopped. */
const FRAME_CAP = 400;

export class Run {
  events: SimEvent[] = [];
  snapshot: Snapshot | undefined;
  /** Virtual time as shown: between two answers it moves with the clock. */
  now = 0;
  quiet = false;
  /** Commands of the script (or of a run gone back in) still to come. */
  scripted = 0;
  /** The furthest this branch has been: the end of the timeline. */
  end = 0;
  playing = false;
  speed: Speed = 1;
  /** Listeners: `change` after new facts, `frame` on every drawn frame while playing. */
  onChange: (fresh: SimEvent[], reset: boolean) => void = () => {};
  onFrame: (now: number) => void = () => {};
  /** A long wait was cut short by this much. */
  onSkip: (ms: number) => void = () => {};
  onPlaying: (playing: boolean) => void = () => {};

  #started?: Worker;
  #next = 1;
  #waiting = new Map<number, { ok: (v: unknown) => void; no: (e: Error) => void }>();
  #last = 0;
  #busy = false;
  #frame = 0;
  /** Bumped when the run is replaced: answers about the old one are dropped. */
  #run = 0;

  /** Loads the engine the first time something is asked of it: most visitors of the home page never do. */
  get #worker(): Worker {
    if (this.#started) return this.#started;
    const worker = this.#started = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
    worker.onmessage = (m: MessageEvent<{ id: number; ok?: unknown; error?: string }>) => {
      const w = this.#waiting.get(m.data.id);
      this.#waiting.delete(m.data.id);
      if (m.data.error === undefined) w?.ok(m.data.ok);
      else w?.no(new Error(m.data.error));
    };
    worker.onerror = () => {
      const e = new Error("the simulator could not start");
      for (const w of this.#waiting.values()) w.no(e);
      this.#waiting.clear();
    };
    return worker;
  }

  #ask<T>(ask: Ask): Promise<T> {
    const id = this.#next++;
    return new Promise<T>((ok, no) => {
      this.#waiting.set(id, { ok: ok as (v: unknown) => void, no });
      this.#worker.postMessage({ id, ask });
    });
  }

  #take(s: State, run: number) {
    if (run !== this.#run) return;
    if (s.fresh) this.events = [];
    this.events.push(...s.events);
    if (s.snapshot) this.snapshot = s.snapshot;
    this.now = s.now;
    this.quiet = s.quiet;
    this.scripted = s.scripted;
    this.end = Math.max(this.end, s.now);
    if (s.fresh || s.snapshot) this.onChange(s.events, s.fresh);
    this.onFrame(this.now);
  }

  async #replace(ask: Ask) {
    const run = ++this.#run;
    this.#busy = false;
    const s = await this.#ask<State>(ask);
    this.#take(s, run);
  }

  open(s: Scenario) {
    this.end = 0;
    return this.#replace({ do: "open", scenario: JSON.stringify(s) });
  }
  start(world: string, seed: string) {
    this.end = 0;
    return this.#replace({ do: "new", world, seed });
  }
  async backTo(event: number) {
    this.pause();
    await this.#replace({ do: "back_to", event });
  }
  async backToTime(ms: number) {
    await this.#replace({ do: "back_to_time", ms });
  }
  /** To any moment of this branch: back by playing it again, on by playing it further. */
  async seek(ms: number) {
    if (ms < this.now) await this.backToTime(ms);
    else await this.runTo(ms);
  }
  /** To just before the last thing that happened. */
  async previous() {
    this.pause();
    const n = this.events.length;
    if (n > 1) await this.backTo(n - 1);
    else await this.backToTime(0);
  }

  /** Gives a command now: from here on it is a new branch. Answers why not, if refused. */
  async give(command: Command): Promise<string | undefined> {
    const run = this.#run;
    const s = await this.#ask<State>({ do: "give", command });
    if (s.refused === undefined && run === this.#run) this.end = s.now;
    this.#take(s, run);
    return s.refused;
  }
  async step() {
    this.pause();
    const run = this.#run;
    this.#take(await this.#ask<State>({ do: "step" }), run);
  }
  /** Runs to a virtual time without drawing what is between. */
  async runTo(ms: number) {
    const run = this.#run;
    for (;;) {
      const s = await this.#ask<State>({ do: "advance", to: ms });
      this.#take(s, run);
      if (run !== this.#run || s.done) return;
    }
  }

  judge() {
    return this.#ask<Report>({ do: "judge" });
  }
  serviceView() {
    return this.#ask<ServiceView>({ do: "service_view" });
  }
  replay() {
    return this.#ask<Scenario>({ do: "replay" });
  }
  digest() {
    return this.#ask<string>({ do: "digest" });
  }
  capabilities() {
    return this.#ask<Capabilities>({ do: "capabilities" });
  }

  play() {
    if (this.playing) return;
    this.playing = true;
    this.#last = performance.now();
    this.onPlaying(true);
    this.#frame = requestAnimationFrame(this.#tick);
  }
  pause() {
    if (!this.playing) return;
    this.playing = false;
    cancelAnimationFrame(this.#frame);
    this.onPlaying(false);
  }
  close() {
    this.pause();
    this.#started?.terminate();
  }

  #tick = (at: number) => {
    if (!this.playing) return;
    this.#frame = requestAnimationFrame(this.#tick);
    if (this.#busy) return;
    const passed = Math.min(FRAME_CAP, Math.max(0, at - this.#last)) * this.speed;
    this.#last = at;
    this.#busy = true;
    const run = this.#run;
    this.#ask<State>({ do: "advance", to: this.now + passed, skip: true }).then(
      (s) => {
        if (s.skipped && run === this.#run) this.onSkip(s.skipped);
        if (run === this.#run) this.#busy = false;
        this.#take(s, run);
      },
      () => this.pause(),
    );
  };
}
