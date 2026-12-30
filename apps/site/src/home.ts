import { front } from "./front/front";
import { board, failed, titles } from "./shell";
import { shows } from "./shows";
import { Theatre } from "./ui/theatre";

const root = document.querySelector<HTMLElement>("#theatre")!;
const theatre = new Theatre(root, { mode: "hero", slot: document.querySelector<HTMLElement>("[data-steps]") });
titles(theatre);
board(theatre);
Object.assign(window, { theatre });

// The same run grows into the simulator, and shrinks back: nothing starts anew.
let from = 0;
const open = (push: boolean) => {
  // Going back, the browser would go to the part the address names, not to where the visitor was.
  history.scrollRestoration = "manual";
  if (push) history.pushState({ sim: true }, "", "/sim/");
  document.title = "Simulator · Songbird";
  from = scrollY;
  begin();
  theatre.setMode("full");
};
const close = () => {
  document.title = "Songbird: private conversations, even on the move";
  theatre.setMode("hero");
  scrollTo({ top: from, behavior: "instant" });
  document.querySelector<HTMLElement>("[data-expand]")?.focus({ preventScroll: true });
};
theatre.onMode = (m) => {
  if (m === "full" && !history.state?.sim) history.pushState({ sim: true }, "", "/sim/");
};
document.querySelector("[data-expand]")?.addEventListener("click", (e) => {
  if ((e as MouseEvent).metaKey || (e as MouseEvent).ctrlKey) return;
  e.preventDefault();
  open(true);
});
for (const a of document.querySelectorAll(".sim-head [data-home]")) {
  a.addEventListener("click", (e) => {
    e.preventDefault();
    if (history.state?.sim) history.back();
    else close();
  });
}
addEventListener("popstate", () => (history.state?.sim ? open(false) : close()));

// The live part loads when it comes near, or when it is asked for: most of this page is about
// something else.
const first = document.querySelector<HTMLButtonElement>("[data-first]");
let early = false, begun = false;
const begin = () => {
  if (begun) return;
  begun = true;
  theatre
    .opening()
    .then(async () => {
      theatre.run.play();
      // A click before the engine was ready isn't lost.
      if (early) await theatre.give({ op: "disconnect", device: "lia.phone" });
      else theatre.demo();
      await theatre.warm();
    })
    .catch((e: unknown) => failed(root, e));
};
first?.addEventListener("click", () => {
  early = true;
  first.setAttribute("aria-busy", "true");
  begin();
});
const near = new IntersectionObserver((all) => {
  if (!all.some((e) => e.isIntersecting)) return;
  near.disconnect();
  begin();
}, { rootMargin: "700px 0px" });
near.observe(root);
front();
shows();
// The pictures above have only now got their height, so a link to a place on the page goes there again.
const place = location.hash.length > 1 && document.getElementById(location.hash.slice(1));
if (place) requestAnimationFrame(() => place.scrollIntoView({ behavior: "instant" }));
