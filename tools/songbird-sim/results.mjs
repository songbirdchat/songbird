// Every corpus scenario through the browser build of the simulator, one JSON line each, in the
// order and form `songbird-sim results` prints them.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const root = new URL("../../", import.meta.url).pathname;
const { initSync, play } = await import(join(root, "apps/site/src/wasm/sim.js"));
initSync({ module: readFileSync(join(root, "apps/site/src/wasm/sim_bg.wasm")) });

const dir = join(root, "tests/simulation/scenarios");
for (const name of readdirSync(dir).filter((n) => n.endsWith(".json")).sort()) {
  const bytes = play(readFileSync(join(dir, name), "utf8"));
  process.stdout.write(`${new TextDecoder().decode(bytes)}\n`);
}
