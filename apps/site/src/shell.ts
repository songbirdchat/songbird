// What the home page and /sim share: starting the scene, the address, and saying so when it
// can't start.
import { decode } from "./ui/share";
import { fill, h } from "./ui/dom";
import { Theatre } from "./ui/theatre";
import { Board } from "./ui/board";
import { experiment } from "./story/experiments";

export const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** The simulator didn't load, or its Wasm didn't. Nothing stands in for it. */
export function failed(root: HTMLElement, e: unknown) {
  const why = e instanceof Error ? e.message : String(e);
  const box = h("div", { class: "failed-sim", role: "alert" }, h("h2", {}, "The simulator didn’t start"), h("p", {}, `Your browser said: ${why}. The simulator is a WebAssembly program; some browsers and settings don’t allow those.`),
    h("div", { class: "th-steps" }, h("button", { type: "button", class: "btn primary", onclick: () => location.reload() }, "Try again"), h("a", { class: "btn", href: "/reliability/" }, "See recorded results")));
  (root.querySelector(".th-stage") ?? root).append(box);
}

export function board(theatre: Theatre): Board {
  const b = new Board(calm(), () => {
    b.leave();
    void theatre.opening().then(() => theatre.run.play());
  });
  b.onPick = (x) => theatre.play(x.id);
  b.onClose = () => {
    b.leave();
    theatre.node.querySelector<HTMLElement>(".tr-btn.main")?.focus();
  };
  theatre.onBoard = () => {
    theatre.run.pause();
    b.over(true);
    document.body.append(b.node);
    b.node.querySelector<HTMLElement>(".ticket")?.focus();
  };
  b.node.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && theatre.state.events.length) b.onClose();
  });
  return b;
}

/** Plays what the address names. Answers whether it named anything. */
export async function address(theatre: Theatre): Promise<boolean> {
  // Names and links of ours need no escapes; anything else names nothing.
  const at = location.hash.slice(1);
  if (!at) return false;
  if (/^r\d+\./.test(at)) {
    try {
      await decode(at);
      await theatre.shared(at);
    } catch (e) {
      await theatre.opening();
      const box = h("div", { class: "failed-sim", role: "alert" }), why = e instanceof Error ? e.message : "it can’t be read";
      fill(box, h("h2", {}, "This link doesn’t play here"), h("p", {}, `${why.charAt(0).toUpperCase()}${why.slice(1)}. Nothing in it was run.`), h("button", { type: "button", class: "btn primary", onclick: () => box.remove() }, "Start a run of my own"));
      theatre.node.querySelector(".th-stage")?.append(box);
    }
    return true;
  }
  const x = experiment(at);
  if (x) await theatre.play(x.id);
  return x !== undefined;
}
export function titles(theatre: Theatre) {
  document.querySelector("[data-title]")?.append(theatre.title);
}
