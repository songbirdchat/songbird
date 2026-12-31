// The scenario library as people meet it: three journeys and what each experiment asks. The
// scenarios themselves are the files the command line plays; nothing here says what happens.
import type { Scenario } from "../engine/types";

const files = import.meta.glob<Scenario>("../../../../tests/simulation/scenarios/*.json", { eager: true, import: "default" });
export const SCENARIOS = new Map(Object.values(files).map((s) => [s.id, s]));

export type JourneyId = "platform" | "tunnel" | "evening";
export interface Journey {
  id: JourneyId;
  title: string;
  word: string;
  question: string;
}
export const JOURNEYS: Journey[] = [
  { id: "platform", title: "The platform", word: "Easy", question: "Who has the message?" },
  { id: "tunnel", title: "Through the tunnel", word: "Tricky", question: "What happens when the signal goes?" },
  { id: "evening", title: "Last connection", word: "Rough", question: "What if a call drops, or a phone is lost?" },
];

export interface Experiment {
  id: string;
  journey: JourneyId;
  title: string;
  question: string;
  /** What is set up, in a sentence or two. */
  setup: string;
  /** What to look at. */
  watch: string[];
  /** The scenario it plays, and others like it. */
  scenario: string;
  variants?: { scenario: string; name: string; /** Where to look, if elsewhere. */ chat?: string; device?: string }[];
  /** Where to look at the start. */
  device: string;
  chat: string;
  follow?: string;
  aim?: string;
}
const G = "platform-six";
export const EXPERIMENTS: Experiment[] = [
  {
    id: "platform-change", journey: "platform", title: "Platform change", question: "Lia is in a tunnel when the platform changes. Does she find out?",
    setup: "Four friends share a group. Lia loses her signal, Mara writes that the platform has changed, and the answer to Mara’s phone is lost on the way.",
    watch: ["Mara’s phone doesn’t send it twice. It reads the group’s log first, and finds its message there.", "Sami and Noa have it at once. Lia’s phone has nothing until it is back.", "Mara’s message turns to delivered only when Lia’s phone says so."],
    scenario: "platform-change", device: "lia.phone", chat: G, follow: "moved",
  },
  {
    id: "one-message-two-screens", journey: "platform", title: "One message, two screens", question: "Noa’s phone is off. Her computer isn’t. Is the message delivered?",
    setup: "Mara writes to Noa. Noa’s phone has no signal, but her computer is on.",
    watch: ["One of Noa’s devices is enough: Mara sees delivered.", "Noa’s phone catches up by itself later. That doesn’t change what Mara sees."],
    scenario: "one-message-two-screens", device: "noa.desktop", chat: "mara", follow: "m1",
  },
  {
    id: "read-or-not", journey: "platform", title: "Read, or not", question: "Sami doesn’t share when he has read something. What do the others see?",
    setup: "Sami has read receipts turned off. Mara writes to the group, Sami writes to Lia, and everyone opens their chats.",
    watch: ["Mara’s message can’t turn to read: Sami’s phone doesn’t say.", "It works both ways: Sami isn’t told either."],
    scenario: "read-or-not", device: "mara.phone", chat: G, follow: "m1",
  },
  {
    id: "second-thoughts", journey: "platform", title: "Second thoughts", question: "A heart, an edit and a voice note, while someone is away.",
    setup: "Lia reacts to Mara’s message, Mara changes its words while Noa’s phone has no signal, and Sami sends Lia a voice note.",
    watch: ["Noa’s phone ends with the changed words, and says that they were changed.", "The voice note counts as played only when Lia plays it."],
    scenario: "second-thoughts", device: "noa.phone", chat: G, follow: "m1",
  },
  {
    id: "new-laptop", journey: "platform", title: "New laptop", question: "Lia links a laptop while messages are on their way. What does it get?",
    setup: "Lia’s phone signs a new list with her laptop on it. The sending service needs three seconds to catch up with that list.",
    watch: ["A message written to the old list is refused and sent again to the new one.", "The laptop starts empty: earlier messages don’t come to it here.", "It reads the group only after it is let in there too."],
    scenario: "new-laptop", device: "lia.laptop", chat: "mara", follow: "after",
  },
  {
    id: "rush-hour", journey: "platform", title: "Rush hour", question: "Sixty-four people in one group, all writing at once.",
    setup: "Messages from every side, one phone without a signal, one app closed in the middle, and then everything is well again.",
    watch: ["Only one message can take the next place in the log. The others try for the one after.", "At the end every phone has read the whole log."],
    scenario: "rush-hour", device: "traveller-7.phone", chat: "rush-hour",
  },
  {
    id: "lost-ack-one-copy", journey: "tunnel", title: "One copy", question: "Lia’s phone says it has the message, and nobody hears it. Does she get it twice?",
    setup: "Mara writes to Lia, who has no signal. When Lia’s phone is back it saves the message and says so, but that word is lost and the connection drops.",
    watch: ["The service offers the message again: it can’t know better.", "Lia’s phone knows it already. She sees one bubble."],
    scenario: "lost-ack-one-copy", device: "lia.phone", chat: "mara", follow: "m1",
  },
  {
    id: "did-it-send", journey: "tunnel", title: "Did it send?", question: "The message is stored, but Mara’s phone never hears that. What now?",
    setup: "Mara writes to Lia. The service stores it, and its answer is lost together with the connection.",
    watch: ["Mara’s phone sends the same message again with the same key.", "Within six hours the service knows that key and stores nothing new. After that Lia’s phone drops the copy."],
    scenario: "did-it-send", variants: [{ scenario: "did-it-send", name: "Back after 4 seconds" }, { scenario: "did-it-send-after-the-window", name: "Back after 6 hours" }],
    device: "mara.phone", chat: "lia", follow: "m1",
  },
  {
    id: "out-of-order", journey: "tunnel", title: "Out of order", question: "The second message’s notice is faster than the first one’s.",
    setup: "Inside the service, the notice for Mara’s first message is slow, and one for a later message comes twice.",
    watch: ["Lia’s session sees a gap, and reads her mailbox instead of guessing.", "She reads everything in the order it was stored, once."],
    scenario: "out-of-order", device: "lia.phone", chat: "mara", follow: "m2",
  },
  {
    id: "a-slow-phone", journey: "tunnel", title: "A slow phone", question: "One phone stops listening. Do the others have to wait?",
    setup: "Sami’s phone stops reading while Mara writes a lot. In the second version Lia’s phone is so busy saving that 512 messages are on their way to it.",
    watch: ["Everyone else goes on as before.", "The service sends no more than 512 unanswered messages, and lets a phone go that takes nothing for 30 seconds."],
    scenario: "a-slow-phone", variants: [{ scenario: "a-slow-phone", name: "Stops listening" }, { scenario: "a-full-window", name: "Too busy to save" }, { scenario: "a-busy-computer", name: "Reconnects while saving" }],
    device: "sami.phone", chat: G,
  },
  {
    id: "photo-on-a-weak-link", journey: "tunnel", title: "Photo on a weak link", question: "A big photo, a thin connection, and it breaks twice.",
    setup: "Mara sends a photo of 60 MB. Her connection breaks while it goes up, and Lia’s while it comes down.",
    watch: ["Going up, it goes on with the part it was at. Coming down, it starts again.", "A file that was changed on the way isn’t shown at all."],
    scenario: "photo-on-a-weak-link", variants: [{ scenario: "photo-on-a-weak-link", name: "It breaks twice" }, { scenario: "a-damaged-photo", name: "Someone changes it" }],
    device: "lia.phone", chat: G, follow: "photo",
  },
  {
    id: "no-signal", journey: "tunnel", title: "No signal", question: "Nobody has a signal, and Mara writes anyway.",
    setup: "Every device loses its connection. Mara’s message waits on her phone.",
    watch: ["Mara’s phone keeps it and says so. Nothing is lost, and nothing is claimed.", "When the signal is back it goes by itself."],
    scenario: "no-signal", device: "mara.phone", chat: G, follow: "m1",
  },
  {
    id: "a-tap-on-the-shoulder", journey: "tunnel", title: "Put away", question: "Lia’s app is closed in her pocket. What wakes it?",
    setup: "Lia has put her phone away. Mara writes to her, and then to the group.",
    watch: ["A direct message wakes Lia’s phone for a moment. The wake-up itself says nothing.", "A group message wakes it too. The service has a sealed address for the phone, and can’t tell whose it is.", "A message that arrives just as the app closes isn’t forgotten: a few seconds later the phone is woken for it."],
    scenario: "a-tap-on-the-shoulder", variants: [{ scenario: "a-tap-on-the-shoulder", name: "In her pocket" }, { scenario: "asleep-through-a-change", name: "The group changes meanwhile", chat: G }, { scenario: "put-away-mid-change", name: "Put away during the change", chat: G }, { scenario: "closed-as-it-catches-up", name: "Sami, just caught up", chat: G, device: "sami.phone" }, { scenario: "an-answer-lost-on-the-way-out", name: "Sami, an answer lost", chat: G, device: "sami.phone" }, { scenario: "removed-while-closed", name: "Noa, taken out meanwhile", chat: G, device: "noa.phone" }, { scenario: "four-weeks-asleep", name: "Four weeks later", chat: G }, { scenario: "closed-too-soon", name: "Closed too soon" }, { scenario: "slow-to-save", name: "Slow to save" }, { scenario: "the-last-wake-up-is-lost", name: "The wake-up is lost", chat: G }, { scenario: "behind-other-windows", name: "Noa, behind other windows", chat: G, device: "noa.desktop" }, { scenario: "away-and-back-at-once", name: "Mara, away and back at once", chat: "notice-board", device: "mara.laptop" }], device: "lia.phone", chat: "mara", follow: "direct",
  },
  {
    id: "missed-call", journey: "evening", title: "Missed call", question: "Mara calls while Lia is in the tunnel. Does the phone ring when she is out?",
    setup: "Mara calls Lia, who has no signal for a minute and a half.",
    watch: ["The service throws the call’s offer away after one minute.", "Lia’s phone doesn’t ring for a call that is long over."],
    scenario: "missed-call", device: "lia.phone", chat: "mara",
  },
  {
    id: "switch-here", journey: "evening", title: "Switch here", question: "Mara takes a call on her phone and wants it on her laptop.",
    setup: "Lia calls Mara with video. Mara answers on her phone, and then carries on at her laptop.",
    watch: ["Both of Mara’s devices ring, and one answer stops the other.", "The laptop joins the same room. Then the phone leaves it."],
    scenario: "switch-here", device: "mara.laptop", chat: "lia",
  },
  {
    id: "group-video", journey: "evening", title: "Group video", question: "Four people on a call. One drops out, one is taken out of the group.",
    setup: "Mara calls the group. Lia’s signal goes for six seconds. Later Mara takes Sami out of the group, and calls again.",
    watch: ["Lia’s picture stands still for the others, and theirs for her. Nobody else notices.", "When the group changes, the call ends for everyone. The next one is for those who are still in it."],
    scenario: "group-video", variants: [{ scenario: "group-video", name: "With video" }, { scenario: "out-of-the-call", name: "Out of the call" }],
    device: "lia.phone", chat: G,
  },
  {
    id: "a-smaller-group", journey: "evening", title: "A smaller group", question: "Noa leaves the group. Who can read what comes next?",
    setup: "Mara writes, takes Noa out of the group, and writes again.",
    watch: ["Noa’s devices keep what they had, and get nothing after.", "In the second version Noa comes back while a message is waiting: its author is asked first."],
    scenario: "a-smaller-group", variants: [{ scenario: "a-smaller-group", name: "Noa leaves" }, { scenario: "a-new-face", name: "Noa comes back" }, { scenario: "the-admin-leaves", name: "The admin’s phone dies" }, { scenario: "two-at-once", name: "Two write at once" }],
    device: "noa.phone", chat: G, follow: "after",
  },
  {
    id: "lost-laptop", journey: "evening", title: "Lost laptop", question: "Sami’s laptop is gone. What does it still get?",
    setup: "Sami’s laptop has no signal. He removes it from his phone, and Mara writes to him and to the group.",
    watch: ["Mara’s phone still names the old laptop: the service refuses that, and her phone reads the new list.", "The laptop gets neither message. When it connects again, it is signed out.", "Where only Mara writes, Sami’s phone may still ask her to take the laptop out of the group. The service sees that someone asked, not who or what."],
    scenario: "lost-laptop", variants: [{ scenario: "lost-laptop", name: "Without a signal" }, { scenario: "removed-as-it-saves", name: "Mara’s, removed as it saves", chat: "noa", device: "mara.laptop" }, { scenario: "lost-where-only-one-writes", name: "Where only Mara writes", chat: "notice-board" }],
    device: "sami.laptop", chat: "mara", follow: "direct",
  },
  {
    id: "start-again", journey: "evening", title: "Start again", question: "The app dies at the worst moment: just before it saves, and just after.",
    setup: "Lia’s app is closed by force while a message is being saved.",
    watch: ["Not saved means not confirmed, so the service still has it.", "Saved but not confirmed means it comes again, and is dropped."],
    scenario: "start-again", variants: [{ scenario: "start-again", name: "While it saves" }, { scenario: "the-store-is-out", name: "The service’s store is out" }, { scenario: "left-too-long", name: "31 days away" }, { scenario: "a-month-away", name: "31 days away, in a group", chat: G }, { scenario: "back-after-a-month", name: "Back in the group", chat: G }],
    device: "lia.phone", chat: "mara", follow: "m1",
  },
];
export const experiment = (id: string) => EXPERIMENTS.find((x) => x.id === id);
/** The experiment that plays a scenario. */
export const playing = (scenario: string) =>
  EXPERIMENTS.find((x) => x.scenario === scenario) ?? EXPERIMENTS.find((x) => x.variants?.some((v) => v.scenario === scenario));
export const inJourney = (j: JourneyId) => EXPERIMENTS.filter((x) => x.journey === j);

/** The run on the home page: the conversation so far, and then it is the visitor's. */
export const OPENING: Scenario = {
  schema: 1, id: "my-run", seed: "7", world: "platform-six",
  actions: [
    { at_ms: 0, op: "send", from: "sami.phone", to: G, fixture: "under-the-clock", id: "clock" },
    { at_ms: 5_000, op: "send", from: "lia.phone", to: G, fixture: "nearly-there", id: "nearly" },
  ],
  finish: { max_events: 200_000 },
};
