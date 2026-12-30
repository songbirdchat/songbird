// Runs the engine off the page's thread. It only carries calls: every decision is the Wasm's.
import init, { Sim, capabilities } from "../wasm/sim.js";
import wasm from "../wasm/sim_bg.wasm?url";
import type { Command } from "./types";

export type Ask =
  | { do: "open"; scenario: string }
  | { do: "new"; world: string; seed: string }
  | { do: "give"; command: Command }
  | { do: "advance"; to: number; skip?: boolean }
  | { do: "step" }
  | { do: "back_to"; event: number }
  | { do: "back_to_time"; ms: number }
  | { do: "judge" }
  | { do: "service_view" }
  | { do: "replay" }
  | { do: "digest" }
  | { do: "capabilities" };

/** The most scheduler steps in one message, so that a pause is never far away. */
const BUDGET = 20_000;
const text = new TextDecoder();
const read = (b: Uint8Array): unknown => JSON.parse(text.decode(b));

let sim: Sim | undefined;
let seen = 0;
let refused: string | undefined;
const ready = init({ module_or_path: wasm });

function state(fresh: boolean, done = true) {
  if (!sim) return {};
  if (fresh) seen = 0;
  const count = sim.count();
  const events = count > seen ? read(sim.events(seen, 5_000)) as unknown[] : [];
  const changed = fresh || events.length > 0;
  seen += events.length;
  return {
    now: sim.now(),
    count,
    quiet: sim.quiet(),
    scripted: sim.scripted(),
    fresh,
    done: done && seen === count,
    events,
    snapshot: changed || refused !== undefined ? read(sim.snapshot()) : undefined,
  };
}

function open(next: Sim) {
  sim?.free();
  sim = next;
  return state(true);
}

function handle(a: Ask): unknown {
  if (a.do === "open") return open(Sim.open(a.scenario));
  if (a.do === "new") return open(new Sim(a.world, a.seed));
  if (a.do === "capabilities") return read(capabilities());
  if (!sim) throw new Error("no run is open");
  switch (a.do) {
    case "give": {
      sim.take_over();
      const answer = read(sim.give(JSON.stringify(a.command))) as { ok?: number; refused?: string };
      refused = answer.refused;
      const s = { ...state(false), ...answer, snapshot: read(sim.snapshot()) };
      refused = undefined;
      return s;
    }
    case "advance": {
      // Nothing happens for a long while: that while isn't shown.
      const lull = a.skip ? sim.lull() : 0;
      return { ...state(false, sim.advance(lull > a.to ? lull : a.to, BUDGET)), skipped: lull > a.to ? lull - a.to : 0 };
    }
    case "step":
      sim.next_event();
      return state(false);
    case "back_to":
      sim.back_to(a.event);
      return state(true);
    case "back_to_time":
      sim.back_to_time(a.ms);
      return state(true);
    case "judge":
      return read(sim.judge());
    case "service_view":
      return read(sim.service_view());
    case "digest":
      return sim.digest();
    case "replay":
      return read(sim.replay());
  }
}

self.onmessage = async (m: MessageEvent<{ id: number; ask: Ask }>) => {
  const { id, ask } = m.data;
  try {
    await ready;
    self.postMessage({ id, ok: handle(ask) });
  } catch (e) {
    self.postMessage({ id, error: e instanceof Error ? e.message : String(e) });
  }
};
