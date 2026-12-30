"use strict";
// The lab's page. The key comes in the address, after the #, and stays in this tab.
const given = location.hash.slice(1);
if (/^[0-9a-f]{48}$/.test(given)) {
  sessionStorage.setItem("key", given);
  history.replaceState(null, "", "/");
}
const key = sessionStorage.getItem("key") ?? "";
const $ = (s) => document.querySelector(s);
const el = (tag, props = {}, ...kids) => {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === false) continue;
    if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else e.setAttribute(k, v === true ? "" : v);
  }
  e.append(...kids.flat().filter((k) => k !== null && k !== undefined && k !== false));
  return e;
};
let quiet = 0;
function say(text) {
  clearTimeout(quiet);
  $("#say").textContent = text;
  $("#say").hidden = false;
  quiet = setTimeout(() => ($("#say").hidden = true), 6000);
}
async function ask(path, body) {
  const r = await fetch(path, { method: body === undefined ? "GET" : "POST", headers: { authorization: `Bearer ${key}` }, body: body === undefined ? undefined : JSON.stringify(body) });
  const v = await r.json().catch(() => ({ error: `the lab answered ${r.status}` }));
  if (!r.ok) throw new Error(v.error);
  return v;
}
const act = (f) => () => f().catch((e) => say(e.message));
const n = (x) => x.toLocaleString("en");

let state, picked, shown, drawn = "";
async function refresh() {
  state = await ask("/api/state");
  const b = state.build;
  $("#build").textContent = `${b.revision.slice(0, 12)}${b.modified ? " with changes" : ""}, engine ${b.engine}, ${state.workers} ${state.workers === 1 ? "worker" : "workers"}`;
  const plant = $("#order select");
  if (plant.length === 1) plant.append(...state.mistakes.map((m) => el("option", { value: m }, m.replaceAll("-", " "))));
  const sign = JSON.stringify([state.jobs, picked]);
  if (sign === drawn) return;
  drawn = sign;
  $("#none").hidden = state.jobs.length > 0;
  const had = document.activeElement?.dataset?.job;
  $("#jobs").replaceChildren(...state.jobs.map((j) => {
    const b = el("button", { type: "button", "data-job": j.id, "aria-current": String(j.id === picked), onclick: () => { picked = j.id; shown = undefined; drawn = ""; refresh(); } },
      el("b", {}, `${j.id}: ${n(j.order.seeds)} seeds from ${n(j.order.first)}`), el("span", { class: `st ${j.state}` }, j.state),
      el("span", { class: "n" }, `${n(j.counts.passed)} passed`, j.order.plant ? `, planted ${j.order.plant}` : ""), el("span", { class: j.counts.failed ? "red n" : "n" }, `${n(j.counts.failed)} failed`),
      el("span", { class: "bar" }));
    const i = el("i");
    i.style.width = `${(j.parts / j.of) * 100}%`;
    b.lastChild.append(i);
    return el("li", {}, b);
  }));
  if (had) $(`#jobs [data-job="${had}"]`)?.focus();
  if (!shown) job();
}

function job() {
  const j = state.jobs.find((x) => x.id === picked);
  if (!j) return;
  const c = j.counts, over = ["done", "cancelled", "broken"].includes(j.state);
  const go = (what, name, cls) => el("button", { type: "button", class: cls, onclick: act(async () => { await ask(`/api/jobs/${j.id}/${what}`, {}); drawn = ""; await refresh(); }) }, name);
  const groups = new Map();
  for (const f of j.failures) groups.set(f.property, [...(groups.get(f.property) ?? []), f]);
  const rate = c.busy_ms ? Math.round((c.ran * 1000) / c.busy_ms) : 0;
  $("#job").replaceChildren(
    el("h2", {}, `Job ${j.id}`), el("p", {}, `${n(j.order.seeds)} seeds from ${n(j.order.first)}, ${j.order.steps} commands each${j.order.plant ? `, with a planted mistake: ${j.order.plant}` : ""}. ${j.parts} of ${j.of} parts are in.`),
    el("div", { class: "row" }, ["queued", "running"].includes(j.state) && go("pause", "Pause"), j.state === "paused" && go("resume", "Go on", "go"), !over && go("cancel", "Cancel", "bad"), j.state === "done" && el("button", { type: "button", onclick: act(() => review(j)) }, "What may be published")),
    table([["Passed", n(c.passed)], ["Failed", n(c.failed)], ["Proved nothing", n(c.inconclusive)], ["Other", n(c.other)], ["One device faulty to the end", n(c.one_left_faulty)], ["Events", n(c.events)], ["Virtual hours", n(Math.floor(c.virtual_ms / 3.6e6))], ["Seeds a second, for each worker", n(rate)],
      ["Kinds of event reached", `${j.cover.kinds} of ${state.kinds}`], ["Steps between them", n(j.cover.transitions)], ["Faults that fired", `${j.cover.faults} of ${state.faults}`], ["Pairs of faults in one run", n(j.cover.pairs)], ["Never reached", j.cover.missed.join(", ") || "nothing"]]),
    el("h3", {}, "Failures"), groups.size ? el("div", {}, ...[...groups].map(([p, all]) => el("div", {}, el("p", {}, el("b", {}, p), ` ${n(all.length)} ${all.length === 1 ? "seed" : "seeds"}. First: ${all[0].because}`),
      el("div", { class: "row" }, ...all.slice(0, 24).map((f) => el("button", { type: "button", disabled: !f.bundle, onclick: act(() => failure(j, f)) }, String(f.seed), f.reduced ? " (reduced)" : "")))))) : el("p", {}, "None so far."),
    el("h3", {}, "Rules"), el("table", {}, el("thead", {}, el("tr", {}, el("th", {}, "Rule"), el("th", {}, "Tested"), el("th", {}, "Broken"))), el("tbody", {}, ...j.checks.map((x) => el("tr", {}, el("td", {}, x.invariant), el("td", {}, n(x.checked)), el("td", { class: x.broken ? "red" : "" }, n(x.broken)))))));
}
const table = (rows) => el("table", {}, el("tbody", {}, ...rows.map(([k, v]) => el("tr", {}, el("th", { scope: "row" }, k), el("td", {}, v)))));
const line = (e) => `${String(e.id).padStart(5)} ${(e.t / 1000).toFixed(3).padStart(10)}  ${e.kind.padEnd(17)} ${e.actor}${e.device ? ` → ${e.device}` : ""}${e.item ? `  ${e.item}` : ""}${e.seq === undefined ? "" : ` #${e.seq}`}${e.outcome ? `  ${e.outcome}` : ""}`;
function trace(events, hits, diff) {
  const from = Math.max(0, Math.min(...hits, events.length) - 60);
  const box = el("div", { class: "ev", tabindex: "0" }, ...events.slice(from, from + 400).map((e, i) => el("div", { class: hits.includes(e.id) ? "hit" : diff !== null && diff !== undefined && from + i === diff ? "diff" : "" }, line(e))));
  requestAnimationFrame(() => box.querySelector(".hit, .diff")?.scrollIntoView({ block: "center" }));
  return box;
}
/** One lane for each device, and one for the services. */
function lanes(events, hits) {
  const who = [...new Set(events.map((e) => e.actor))].slice(0, 14), end = Math.max(1, events.at(-1)?.t ?? 1), w = 900, S = "http://www.w3.org/2000/svg";
  const s = document.createElementNS(S, "svg");
  s.setAttribute("viewBox", `0 0 ${w} ${who.length * 26 + 10}`);
  s.setAttribute("width", w);
  s.setAttribute("role", "img");
  s.setAttribute("aria-label", "Events by device over time");
  const add = (tag, a, text) => { const e = document.createElementNS(S, tag); for (const [k, v] of Object.entries(a)) e.setAttribute(k, v); if (text) e.textContent = text; s.append(e); return e; };
  who.forEach((x, i) => { add("text", { x: 8, y: i * 26 + 22 }, x); add("line", { x1: 130, x2: w - 10, y1: i * 26 + 18, y2: i * 26 + 18, stroke: "var(--line)" }); });
  for (const e of events.slice(0, 4000)) {
    const y = who.indexOf(e.actor), hit = hits.includes(e.id);
    if (y >= 0) add("circle", { cx: 130 + (e.t / end) * (w - 145), cy: y * 26 + 18, r: hit ? 6 : 2.6, fill: hit ? "var(--bad)" : e.actor === "control" ? "var(--warn)" : "var(--main)" }).append(Object.assign(document.createElementNS(S, "title"), { textContent: line(e) }));
  }
  return el("div", { class: "lanes" }, s);
}
async function failure(j, f) {
  shown = f.seed;
  const [a, b] = await Promise.all([ask(`/api/failures/${j.id}/${f.seed}/full`), f.reduced ? ask(`/api/failures/${j.id}/${f.seed}/reduced`) : undefined]);
  const x = b ?? a, find = x.report.findings[0], hits = find ? [find.event, ...find.history].filter((e) => e !== null) : [];
  const path = `target/sim-lab/jobs/${j.id}/${f.seed}${b ? ".min" : ""}.sbr`, cmd = `cargo xtask sim replay --bundle ${path}`;
  // The same scenario without the planted mistake, or with other dice: where does it part?
  const other = a.planted ? { scenario: x.scenario, plant: [a.planted, null] } : { scenario: x.scenario, seeds: [x.scenario.seed, String(Number(x.scenario.seed) + 1)] };
  const two = await ask("/api/compare", other);
  $("#job").replaceChildren(
    el("div", { class: "row" }, el("button", { type: "button", onclick: () => { shown = undefined; job(); } }, `Back to job ${j.id}`), !b && el("button", { type: "button", class: "go", onclick: act(async () => { say("Reducing…"); const r = await ask(`/api/failures/${j.id}/${f.seed}/reduce`, {}); say(`${r.actions} commands left, after ${r.tries} runs.`); drawn = ""; await refresh(); await failure(j, { ...f, reduced: true }); }) }, "Make it smaller"),
      el("button", { type: "button", onclick: act(async () => { await navigator.clipboard.writeText(cmd); say("Copied."); }) }, "Copy the replay command")),
    el("h2", {}, `Seed ${f.seed}${b ? ", reduced" : ""}`), el("p", { class: "red" }, x.report.because), el("p", {}, x.same ? "Played again just now: the same trace and the same judgement." : "Played again just now, it gives something else than was recorded. The source has changed."),
    b ? el("p", {}, `${b.scenario.actions.length} of ${b.original} commands are enough.`) : "", el("pre", {}, x.scenario.actions.map((y) => JSON.stringify(y)).join("\n")),
    el("h3", {}, "By device"), lanes(x.events, hits),
    el("h3", {}, a.planted ? "With the mistake, and without" : "With these dice, and with the next"), el("p", {}, two.differ_at === null ? "The two runs are the same." : `They part at event ${two.differ_at + 1}. Without it: ${two.reports[1].report.because}.`),
    el("div", { class: "two" }, trace(two.events[0], hits, two.differ_at), trace(two.events[1], [], two.differ_at)));
}
async function review(j) {
  shown = "review";
  const v = await ask(`/api/export/${j.id}`);
  $("#job").replaceChildren(el("div", { class: "row" }, el("button", { type: "button", onclick: () => { shown = undefined; job(); } }, `Back to job ${j.id}`)), el("h2", {}, "What may be published"),
    el("p", {}, "These fields, and no others. The export checks them again for addresses, paths and anything that could be a key."), el("pre", {}, JSON.stringify(v, null, 2)),
    el("button", { type: "button", class: "go", onclick: act(async () => { const r = await ask(`/api/export/${j.id}`, {}); await navigator.clipboard.writeText(r.next).catch(() => {}); say(`Kept. Now run: ${r.next}`); }) }, "I have read it"));
}
$("#order").addEventListener("submit", (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  act(async () => {
    const r = await ask("/api/jobs", { first: Number(f.get("first")), seeds: Number(f.get("seeds")), steps: Number(f.get("steps")), plant: f.get("plant") || null });
    if (!r.new) say(`Job ${r.id} has done exactly that already.`);
    picked = r.id;
    shown = undefined;
    drawn = "";
    await refresh();
  })();
});
$("#stop").addEventListener("click", act(async () => { await ask("/api/stop", {}); await refresh(); }));
(async function tick() {
  try {
    if (!document.hidden || !state) await refresh();
  } catch (e) {
    say(e.message === "Failed to fetch" ? "The lab is closed." : e.message);
  }
  setTimeout(tick, 1000);
})();
