// The phone beside "Say it, show it, settle it": one chat, and what a chat can hold. Pictures of
// the app made of its own colours and shapes; no run, and no control in it does anything.
import { avatar, groupAvatar } from "../app/faces";
import { tick } from "../app/screen";
import { fill, h, icon } from "../ui/dom";
import { art, sea } from "./art";

type Kid = Node | string | null;
const bubble = (by: string, time: string, ...kids: Kid[]) => {
  const out = by === "mara";
  return h("div", { class: `b lead ${out ? "out" : "in"}` }, out ? null : h("span", { class: "b-face" }, avatar(by, 26)),
    h("div", { class: "b-box" }, out ? null : h("b", { class: "b-name", data: { by } }, by[0]!.toUpperCase() + by.slice(1)), ...kids, h("span", { class: "b-meta" }, time, out ? tick("read", 15) : null)));
};
const text = (s: string) => h("span", { class: "b-text" }, s);
const react = (b: HTMLElement, s: string) => {
  b.querySelector(".b-box")?.append(h("span", { class: "x-react" }, s));
  return b;
};
const bars = (n: number, played = 0) => h("span", { class: "bars" }, ...Array.from({ length: n }, (_, i) => h("i", { style: `height:${6 + Math.round(Math.abs(Math.sin(i * 1.7) * Math.cos(i * .43)) * 18)}px;opacity:${i < played ? 1 : .45}` })));
const option = (name: string, who: string[], of: number) => h("div", { class: "x-opt" }, h("span", {}, name), h("span", { class: "x-who" }, ...who.map((w) => avatar(w, 20))), h("i", { style: `--part:${who.length / of}` }));

const CARDS: Record<string, () => Kid[]> = {
  photos: () => [
    bubble("sami", "17:20", text("Found it! We had this exact view last year.")),
    react(bubble("sami", "17:21", h("div", { class: "x-album" }, sea("noon"), sea("dusk"), sea("night"))), "Lia, Noa ❤️"),
    bubble("mara", "17:22", text("The middle one goes on my wall.")),
  ],
  voice: () => [
    bubble("mara", "18:02", text("Are you there yet?")),
    bubble("lia", "18:04", h("div", { class: "x-voice" }, h("i", {}, icon("play", 16)), h("span", {}, bars(26, 11), h("small", {}, "0:19")))),
    bubble("mara", "18:05", text("I heard “seagull” and “my sandwich”. Say no more.")),
  ],
  poll: () => [
    bubble("noa", "12:10", h("div", { class: "x-poll" }, h("b", {}, "Where do we eat tonight?"), option("The harbour", ["mara", "lia"], 4), option("The one with the cat", ["noa"], 4), option("We cook", ["sami"], 4), h("small", {}, "4 votes"))),
    bubble("sami", "12:12", text("I voted for cooking so that somebody would.")),
  ],
  place: () => [
    bubble("lia", "17:36", text("Follow the bike.")),
    bubble("lia", "17:36", h("div", { class: "x-map" }, art("map"), h("span", { class: "x-pin" }, avatar("lia", 34)), h("div", {}, h("b", {}, "Live location"), h("small", {}, "14 min left")))),
    bubble("mara", "17:38", text("You’re going the wrong way.")),
  ],
  sticker: () => [
    bubble("noa", "19:40", text("It rained the whole day.")),
    h("div", { class: "x-sticker" }, art("sami")),
    bubble("mara", "19:41", text("I told you not to make that one into a sticker.")),
    react(bubble("noa", "19:41", text("Too late.")), "Lia 😂"),
  ],
  gone: () => [
    h("div", { class: "ch-day" }, h("span", {}, "Messages go away after 1 day")),
    bubble("sami", "21:15", text("The door code is on its way. Then forget it.")),
    bubble("sami", "21:15", h("div", { class: "x-once" }, h("i", {}, "1"), h("span", {}, h("b", {}, "Photo"), h("small", {}, "Opens once")))),
    bubble("mara", "21:16", text("Forgotten already.")),
  ],
};

export function phone(at: HTMLElement, picks: HTMLElement) {
  const log = h("div", { class: "ch-log" });
  const head = h("div", { class: "ch-head" }, h("span", { class: "ch-icon" }, icon("back")), groupAvatar(["lia", "sami"], 38), h("div", { class: "ch-title" }, h("b", {}, "Coast weekend"), h("span", {}, "Mara, Lia, Sami, Noa")), h("span", { class: "ch-icon" }, icon("phone")), h("span", { class: "ch-icon" }, icon("video")));
  const foot = h("div", { class: "co" }, h("div", { class: "co-form" }, h("span", { class: "co-side" }, icon("photo")), h("span", { class: "x-field" }, "Message"), h("span", { class: "co-side" }, icon("mic"))));
  fill(at, h("div", { class: "screen", role: "img", "data-os": "ios" }, h("div", { class: "ph-top" }, h("span", {}, "17:36"), h("span", { class: "ph-cam" }), h("span", { class: "ph-signal", "data-on": "true" }, ...Array.from({ length: 4 }, () => h("i")))), h("div", { class: "ph-body" }, h("div", { class: "ch-pane" }, head, log, foot))));
  const screen = at.firstElementChild!;
  const show = (b: HTMLElement) => {
    for (const x of picks.children) x.setAttribute("aria-pressed", String(x === b));
    fill(log, ...(CARDS[b.dataset.pick ?? ""]?.() ?? []));
    log.scrollTop = log.scrollHeight;
    screen.setAttribute("aria-label", `A group chat: ${b.querySelector("b")?.textContent?.toLowerCase()}`);
  };
  picks.addEventListener("click", (e) => {
    const b = (e.target as Element).closest<HTMLElement>("[data-pick]");
    if (b) show(b);
  });
  show(picks.firstElementChild as HTMLElement);
}
