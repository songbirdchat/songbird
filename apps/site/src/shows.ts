// The scenes beside the words of the home page and of "How it works". Each is a moment of a real
// run, played when it comes into view; one engine serves all of them.
import { Screen, STATUS } from "./app/screen";
import { Run } from "./engine/run";
import type { ServiceView, Snapshot, Status } from "./engine/types";
import { deviceName, nameOf, words } from "./story/cast";
import { SCENARIOS } from "./story/experiments";
import { own } from "./story/tell";
import { fill, h, plural, span } from "./ui/dom";

const nothing = { give: () => {}, show: () => {}, follow: () => {} };
let run: Run | undefined;
let queue: Promise<unknown> = Promise.resolve();
/** The run of a scenario at each of the times. One after the other: there is one engine. */
function moments<T>(scenario: string, times: number[], read: (s: Snapshot, r: Run) => Promise<T> | T): Promise<T[]> {
  const job = queue.then(async () => {
    const s = SCENARIOS.get(scenario);
    if (!s) throw new Error(`no scenario ${scenario}`);
    run ??= new Run();
    await run.open(s);
    const out: T[] = [];
    for (const t of times) {
      await run.runTo(t);
      if (run.snapshot) out.push(await read(run.snapshot, run));
    }
    return out;
  });
  queue = job.catch(() => {});
  return job;
}
function choose(names: string[], pick: (i: number) => void) {
  const box = h("div", { class: "choose", role: "group" }, ...names.map((n, i) => h("button", { type: "button", "aria-pressed": String(i === 0), onclick: () => {
    [...box.children].forEach((b, k) => b.setAttribute("aria-pressed", String(k === i)));
    pick(i);
  } }, n)));
  return box;
}

/** A show stands in its place, unseen, from the start: nothing below it moves when its run is ready. */
interface Show {
  nodes: Node[];
  load(): Promise<void>;
}

const SHOWS: Record<string, () => Show> = {
  devices() {
    let shots: Snapshot[] = [];
    const phone = new Screen(nothing), computer = new Screen(nothing);
    computer.node.classList.add("wide");
    const line = (status: string, rest: string) => `Mara sees: ${status}. ${rest}`;
    const said = h("p", { class: "said", role: "status" }, line("delivered", "Noa’s phone has no signal; 1 sealed copy waits for it."));
    const draw = (i: number) => {
      const s = shots[i];
      if (!s) return;
      phone.update(s, "noa.phone", "mara");
      computer.update(s, "noa.desktop", "mara");
      const m = own(s, "m1")?.m;
      const p = s.devices.find((d) => d.alias === "noa.phone");
      said.textContent = line(m?.status ? STATUS[m.status].toLowerCase() : "nothing", p?.signal ? "Noa’s phone has the message now, too." : `Noa’s phone has no signal; ${plural(p?.waiting_total ?? 0, "sealed copy", "sealed copies")} ${p?.waiting_total === 1 ? "waits" : "wait"} for it.`);
    };
    return {
      nodes: [choose(["Phone off", "Phone back"], draw), h("div", { class: "screens", inert: true }, computer.node, phone.node), said],
      async load() {
        shots = await moments("one-message-two-screens", [6_000, 14_000], (s) => s);
        draw(0);
      },
    };
  },
  views() {
    let views: (() => void)[] = [];
    const box = h("div", { class: "sees", role: "status" });
    const dl = (rows: Record<string, string>) => h("dl", {}, ...Object.entries(rows).map(([k, x]) => h("div", {}, h("dt", {}, k), h("dd", {}, x))));
    const from = (device: string, fixture: string, status: string) => fill(box, h("b", {}, device), dl({ Words: `“${words(fixture)}”`, To: "Noa", Status: status }));
    const sent = SCENARIOS.get("one-message-two-screens")?.actions.find((a) => a.op === "send");
    from(deviceName("mara.phone"), sent?.op === "send" ? sent.fixture : "", STATUS.delivered);
    return {
      nodes: [choose(["Mara", "The service", "Noa"], (i) => views[i]?.()), box, h("p", { class: "said" }, "The service also learns when a device connects, from which address, and how much it sends. ", h("a", { href: "/privacy/" }, "All of it, in one table"))],
      async load() {
        const [v] = await moments("one-message-two-screens", [6_000], async (s, r) => ({ s, service: (await r.serviceView()) as ServiceView }));
        if (!v) return;
        const f = own(v.s, "m1");
        const seen = v.s.devices.find((d) => d.alias === "noa.desktop")?.messages.find((m) => m.id === "m1");
        const waits = v.service.mailboxes.filter((m) => m.envelopes.length);
        views = [
          () => from(f ? deviceName(f.d.alias) : "", f?.m.fixture ?? "", f?.m.status ? STATUS[f.m.status as Status] : ""),
          () => fill(box, h("b", {}, "The delivery service"), dl({ "Waiting": waits.map((m) => `${plural(m.envelopes.length, "sealed envelope")} for device ${m.device}`).join(", ") || "nothing", "Stored": waits[0] ? `${span(v.s.now - waits[0].envelopes[0]!.stored_at)} ago` : "", "Words": "It has none", "From": "Not kept with the envelope", Connected: `${plural(v.service.sessions.length, "device")}` })),
          () => fill(box, h("b", {}, "Noa’s computer"), dl({ Words: `“${words(seen?.fixture ?? "")}”`, From: nameOf(seen?.author.split(".")[0] ?? ""), Opened: seen?.read ? "Yes" : "Not yet" })),
        ];
        views[0]?.();
      },
    };
  },
  calls() {
    let shots: Snapshot[] = [];
    const lia = new Screen(nothing), mara = new Screen(nothing);
    const text = ["Everyone sees everyone.", "Lia’s signal is gone. Mara still sees Sami and Noa move; Lia’s last picture stays.", "The signal is back, and new pictures come both ways. The seconds between are gone."];
    const said = h("p", { class: "said", role: "status" }, text[0]!);
    const draw = (i: number) => {
      const s = shots[i];
      if (!s) return;
      for (const [x, d] of [[mara, "mara.phone"], [lia, "lia.phone"]] as const) {
        x.update(s, d, "platform-six");
        x.frame(s.now);
      }
      said.textContent = text[i] ?? "";
    };
    return {
      nodes: [choose(["Before", "In the tunnel", "After"], draw), h("div", { class: "screens", inert: true }, mara.node, lia.node), said],
      async load() {
        shots = await moments("group-video", [10_500, 16_500, 22_000], (s) => s);
        draw(0);
      },
    };
  },
};

export function shows() {
  const loads = new Map<Element, () => Promise<void>>();
  const seen = new IntersectionObserver((all) => {
    for (const e of all) {
      if (!e.isIntersecting) continue;
      seen.unobserve(e.target);
      const at = e.target as HTMLElement;
      loads.get(at)?.()
        .catch(() => fill(at, h("p", { class: "said" }, "This part needs WebAssembly, which didn’t start here.")))
        .finally(() => at.removeAttribute("aria-busy"));
    }
  }, { rootMargin: "600px 0px" });
  for (const at of document.querySelectorAll<HTMLElement>("[data-show]")) {
    const show = SHOWS[at.dataset.show ?? ""]?.();
    if (!show) continue;
    at.setAttribute("aria-busy", "true");
    fill(at, ...show.nodes);
    loads.set(at, show.load);
    seen.observe(at);
  }
}
