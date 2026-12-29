// Writes the reliability pages from the published runs in evidence/. Without a run, or with one
// that isn't in order, the pages say so. Nothing here adds up or rounds in anyone's favour.
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const site = fileURLToPath(new URL("../", import.meta.url));
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const n = (x) => Number(x).toLocaleString("en");
const day = (d) => new Date(`${d}T12:00:00Z`).toLocaleDateString("en", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
const FIELDS = ["format", "id", "date", "build", "machine", "scenarios", "rehearsals", "campaign", "native", "same_in_browser", "not_covered", "digest"];

/** The same strictness as `cargo xtask sim export --check`, as far as a page needs it. */
function read(file) {
  const e = JSON.parse(readFileSync(join(site, "evidence", file), "utf8"));
  const odd = Object.keys(e).filter((k) => !FIELDS.includes(k));
  if (odd.length) throw new Error(`fields nobody allowed: ${odd}`);
  if (e.format !== 1 || `${e.id}.json` !== file || !/^[a-z0-9-]+$/.test(e.id) || !/^\d{4}-\d\d-\d\d$/.test(e.date)) throw new Error("not a published run");
  return e;
}
const runs = [], broken = [];
for (const f of readdirSync(join(site, "evidence")).filter((f) => f.endsWith(".json")).sort().reverse()) {
  try {
    runs.push(read(f));
  } catch (e) {
    broken.push(f);
    console.error(`${f}: ${e.message}`);
  }
}

const page = (path, title, desc, body, extra = "") => {
  mkdirSync(join(site, path), { recursive: true });
  writeFileSync(join(site, path, "index.html"), `<!doctype html>
<html lang="en">
<head>
<!--#head-->
<title>${title} · Songbird</title>
<meta name="description" content="${desc}">
${extra}<link rel="stylesheet" href="/src/styles/site.css">
</head>
<body>
<!--#header-->
<main id="main" class="read"><div class="wrap">
<article>
${body}
</article>
</div></main>
<!--#footer-->
</body>
</html>
`);
};
const state = (ok, text) => `<span class="state ${ok ? "passed" : "failed"}">${text}</span>`;
const table = (head, rows) => `<div class="scroll"><table><thead><tr>${head.map((h) => `<th>${h}</th>`).join("")}</tr></thead><tbody>${rows.map((r) => `<tr>${r.map((c) => `<td>${c}</td>`).join("")}</tr>`).join("\n")}</tbody></table></div>`;
const built = (e) => `<code>${e.build.revision.slice(0, 12)}</code>${e.build.modified ? " with changes that weren’t committed yet" : ""}`;

function summary(e) {
  const c = e.campaign, sum = (k) => e.native.reduce((a, x) => a + x[k], 0);
  const rows = [];
  if (c) rows.push(["Random runs in the simulator", n(c.ran), n(c.passed), n(c.ran - c.passed)]);
  if (e.scenarios.length) rows.push(["Written scenarios in the simulator", n(e.scenarios.length), n(e.scenarios.filter((s) => s.outcome === "passed").length), n(e.scenarios.filter((s) => s.outcome !== "passed").length)]);
  if (e.native.length) rows.push(["Tests of the real programs", n(sum("passed") + sum("failed") + sum("skipped")), n(sum("passed")), `${n(sum("failed"))} failed, ${n(sum("skipped"))} not run`]);
  return table(["", "Ran", "Passed", "Didn’t"], rows);
}

// What the simulator's Evidence tab says of the last run, and that every test it names is there.
const newest = runs[0];
writeFileSync(join(site, "src/evidence.json"), `${JSON.stringify({ id: newest?.id ?? "", date: newest ? day(newest.date) : "", suites: (newest?.native ?? []).map(({ suite, passed, failed, skipped }) => ({ suite, passed, failed, skipped })) }, null, 1)}\n`);
const beside = readFileSync(join(site, "src/story/native.ts"), "utf8").replaceAll("${E2E}", "tests/e2e/tests/");
for (const [, file, test] of beside.matchAll(/file: [`"]([^`"]+)[`"], test: "(\w+)"/g)) {
  if (!readFileSync(join(site, "../..", file), "utf8").match(`async fn ${test}\\(|"${test}: `)) throw new Error(`${file} has no test ${test}`);
}

rmSync(join(site, "reliability/runs"), { recursive: true, force: true });
for (const e of runs) {
  const c = e.campaign;
  page(`reliability/runs/${e.id}`, `Test run of ${day(e.date)}`, `What was tested on ${day(e.date)}, what failed, and what this run doesn’t cover.`, `
<h1>Test run of ${day(e.date)}</h1>
<p class="lead">Source ${built(e)}, on ${esc(e.machine)}. This is a test in a laboratory, not a measurement of the running service.</p>
${summary(e)}
${e.native.length ? `<h2>The real programs</h2>
<p>These tests run the actual client, services, database and encryption, on one machine.</p>
${table(["Suite", "What it covers", "Result"], e.native.map((x) => [`<b>${esc(x.suite)}</b><br><code>${esc(x.command)}</code>`, esc(x.covers), `${state(x.failed === 0, x.failed ? `${n(x.failed)} failed` : "Passed")}<br>${n(x.passed)} passed${x.skipped ? `, ${n(x.skipped)} not run` : ""}${x.note ? `<p class="src">${esc(x.note)}</p>` : ""}`]))}` : ""}
${c ? `<h2>Random runs</h2>
<p>Each run is a made-up day for two to four people: messages, photos, calls and changes of members, while connections break and apps are closed. A separate checker reads only what was observed. In ${n(c.one_left_faulty)} of the ${n(c.ran)} runs one device stayed broken to the end, and the others had to go on.</p>
${table(["", ""], [["Seeds", `${n(c.first_seed)} to ${n(c.first_seed + c.ran - 1)}`], ["Passed", n(c.passed)], ["Failed", n(c.failed)], ["Proved nothing", n(c.inconclusive + c.other)], ["Events", n(c.events)], ["Time in the simulated world", `${n(c.virtual_hours)} hours`], ["Kinds of event reached", `${c.kinds[0]} of ${c.kinds[1]}`], ["Never reached", c.kinds_missed.length ? c.kinds_missed.map((k) => `<code>${esc(k)}</code>`).join(" ") : "None"], ["Kinds of fault that happened", `${c.faults[0]} of ${c.faults[1]}`], ["Speed", `${n(c.seeds_per_s)} runs a second on ${n(c.threads)} threads`], ["Digest of all traces", `<code>${esc(c.digest)}</code>`]])}
<h3>Rules, and how often they were put to the test</h3>
${table(["Rule", "Tested", "Broken"], Object.entries(c.checks).map(([k, [t, b]]) => [`<code>${esc(k)}</code>`, n(t), n(b)]))}` : ""}
${e.scenarios.length ? `<h2>Scenarios</h2>
<p>Each of these can be played in the <a href="/sim/">simulator</a>. ${e.same_in_browser ? `In ${n(e.same_in_browser)} of them the program for browsers and the one for this machine gave exactly the same bytes.` : ""}</p>
${table(["Scenario", "Result", "Trace"], e.scenarios.map((s) => [`<b>${esc(s.id.replaceAll("-", " "))}</b><br>${n(s.events)} events`, `${state(s.outcome === "passed", s.outcome === "passed" ? "Passed" : esc(s.outcome))}${s.outcome === "passed" ? "" : `<br>${esc(s.because)}`}`, `<code>${esc(s.trace.slice(0, 12))}</code>`]))}` : ""}
${e.rehearsals.length ? `<h2>Does the checker notice?</h2>
<p>A checker that never complains proves little. So mistakes are planted on purpose, in the test program only, and it has to name the rule each one breaks.</p>
${table(["Planted mistake", "Rule", "Noticed"], e.rehearsals.map((r) => [esc(r.mistake.replaceAll("-", " ")), `<code>${esc(r.property)}</code>`, r.caught ? "Yes" : "<b>No</b>"]))}` : ""}
<h2>What this run doesn’t cover</h2>
<ul>${e.not_covered.map((x) => `<li>${esc(x)}</li>`).join("\n")}</ul>
<h2>Run it yourself</h2>
<pre><code>git clone https://github.com/songbirdchat/songbird
cd songbird
cargo xtask sim verify${c ? ` --seeds ${c.ran}` : ""}</code></pre>
<p>The same source and compiler give the same traces. A test of the real programs isn’t repeatable to the byte: threads and networks aren’t.</p>
<p><a href="/reliability/">All published runs</a></p>`);
}

const last = runs[0];
page("reliability", "Reliability", "What is tested, what was found, and what no test can show.", `
<h1>Reliability</h1>
<p class="lead">What was tested, on which day and which source, and what failed. This page doesn’t say how the service is doing right now: nothing here is live.</p>
${last ? `<h2 id="last">The last published run: ${day(last.date)}</h2>
<p>Source ${built(last)}. ${last.build.modified ? "It hasn’t been released." : ""}</p>
${summary(last)}
<p><a class="btn" href="/reliability/runs/${last.id}/">Everything about this run</a></p>` : `<div class="note-box warn"><p>There is no published run at the moment${broken.length ? ": the last one isn’t in order, so it isn’t shown" : ""}.</p></div>`}
<h2 id="how">How it is tested</h2>
<h3>The simulator</h3>
<p>A small world in which every delay and every fault is a decision of the program, so that a run can be repeated exactly. The rules that decide what is sent, repeated, confirmed and shown are the same source files the apps and services are built from. Everything around them is a model: the network, the storage, group logs, calls. A mistake in the model can hide a mistake in the product, and that is why there is a second kind of test.</p>
<h3>The real programs</h3>
<p>The actual client, with its encrypted store, talks to the actual services and database on one machine. Some of these tests break a connection at the same places as the simulator, and compare what comes out.</p>
<h2 id="found">What it has found</h2>
<ul>
<li>When two people wrote to a group at the same moment, the second message waited at least two seconds for its turn. It now goes next at once.</li>
<li>On a linked device, one’s own group message could say “delivered” before anyone else had it.</li>
<li>One direct message that couldn’t be sent held up all others, to everybody.</li>
<li>When the phone of whoever changed a group’s members died in the middle of it, the group waited until that phone was back. Everyone now gets the new keys first, and the change is made last.</li>
<li>A phone whose app was closed just as it caught up with a group could stay silent for that group until it was opened again.</li>
<li>A message that arrived in the moment an app closed gave no notice. The phone is now woken for it a few seconds later.</li>
<li>A phone whose last wake-up for a group was lost stayed silent for that group. It now looks by itself a few times a day, when the phone allows it, and fetches the keys of a change it missed.</li>
<li>An app that was opened while an earlier connection of its own was still being made could lose the new one for good.</li>
<li>An older connection that was late could push out a newer one of the same device.</li>
</ul>
<p>These are fixed in the source of the last run above, each with a test that failed before.</p>
<h2 id="open">What is open</h2>
<ul>
<li>Wake-ups for group messages are new. They are tested against the real services, but not yet on real phones.</li>
<li>A device that was away for more than 30 days misses part of a group. The app says so, and someone in the group has to add it again.</li>
</ul>
<h2 id="limits">What no test shows</h2>
<p>That something works always. A hundred thousand runs that pass are a hundred thousand runs. They say nothing about faults nobody thought of, about a million people at once, or about the phone in your hand.</p>
${runs.length > 1 ? `<h2>All published runs</h2><ul>${runs.map((e) => `<li><a href="/reliability/runs/${e.id}/">${day(e.date)}</a></li>`).join("")}</ul>` : ""}
<p><a class="btn primary" href="/sim/">Break it yourself</a></p>`);
console.log(`${runs.length} published ${runs.length === 1 ? "run" : "runs"}${broken.length ? `, ${broken.length} not in order` : ""}`);
