// Checks what the pages say: each marked claim has a source that still says so, and nothing is
// promised that nobody can keep.
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const site = fileURLToPath(new URL("../", import.meta.url));
const root = join(site, "../..");
const wrong = [];
const flat = (s) => s.replace(/\s+/g, " ");

const pages = ["index.html", "404.html", ...readdirSync(site, { recursive: true }).map(String).filter((f) => /^(?!node_modules|dist|src|partials|gallery).+\/index\.html$/.test(f))];
const claims = JSON.parse(readFileSync(join(site, "claims.json"), "utf8")).claims;
const known = new Map(claims.map((c) => [c.id, c]));
if (known.size !== claims.length) wrong.push("claims.json: an id is there twice");
const used = new Set();
for (const p of pages) {
  const html = readFileSync(join(site, p), "utf8");
  for (const [, id, text] of html.matchAll(/<span data-claim="([\w-]+)">(.*?)<\/span>/gs)) {
    used.add(id);
    const c = known.get(id);
    if (!c) wrong.push(`${p}: “${id}” has no entry in claims.json`);
    else if (c.says !== text && !text.startsWith(c.says)) wrong.push(`${p}: “${id}” says something else than claims.json`);
  }
  const text = html.replace(/<(script|style)[\s\S]*?<\/\1>/g, "").replace(/<[^>]+>/g, " ");
  for (const no of [/\bunbreakable\b/i, /\bunhackable\b/i, /military[- ]grade/i, /\b100\s?% (?:secure|private|safe)/i, /all secure/i, /\bguarantee/i, /zero downtime/i, /\buptime\b/i, /completely (?:private|anonymous|secure)/i, /never (?:lose|fail)s?\b/i, /—/, /!\s/]) {
    if (no.test(text)) wrong.push(`${p}: ${no}`);
  }
}
for (const c of claims) {
  if (!used.has(c.id)) wrong.push(`claims.json: “${c.id}” is on no page`);
  if (!c.source.length) wrong.push(`claims.json: “${c.id}” has no source`);
  for (const s of c.source) {
    const at = join(root, s.file);
    if (!existsSync(at)) wrong.push(`${c.id}: ${s.file} is gone`);
    else if (!flat(readFileSync(at, "utf8")).includes(flat(s.has))) wrong.push(`${c.id}: ${s.file} no longer says “${s.has}”`);
  }
}
// Other people's products change without telling us.
const looked = /Looked up on (\d+ \w+ \d{4})/.exec(readFileSync(join(site, "index.html"), "utf8"))?.[1];
if (looked && Date.now() - Date.parse(looked) > 90 * 86_400_000) console.warn(`the comparison is from ${looked}: look everything up again (docs/reports)`);
// A scenario that no experiment plays can't be reached from the simulator.
const played = new Set([...readFileSync(join(site, "src/story/experiments.ts"), "utf8").matchAll(/scenario: "([\w-]+)"/g)].map((m) => m[1]));
const kept = new Set(readdirSync(join(root, "tests/simulation/scenarios")).filter((f) => f.endsWith(".json")).map((f) => f.slice(0, -5)));
for (const s of kept) if (!played.has(s)) wrong.push(`experiments.ts: no experiment plays “${s}”`);
for (const s of played) if (!kept.has(s)) wrong.push(`experiments.ts: “${s}” is not a scenario`);
if (wrong.length) {
  console.error(wrong.join("\n"));
  process.exit(1);
}
console.log(`${pages.length} pages, ${claims.length} claims, each with a source`);
