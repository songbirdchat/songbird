// Who is in the story, and the words of its prepared messages. The engine never holds a word:
// it knows a message by its alias and the name of its fixture.
export interface Person {
  alias: string;
  name: string;
  where: string;
  avatar: string;
}
export const PEOPLE: Record<string, Person> = {
  mara: { alias: "mara", name: "Mara", where: "on platform 4", avatar: "avatar-3" },
  lia: { alias: "lia", name: "Lia", where: "on the train", avatar: "avatar-1" },
  sami: { alias: "sami", name: "Sami", where: "in the café", avatar: "avatar-4" },
  noa: { alias: "noa", name: "Noa", where: "at home", avatar: "avatar-2" },
};
export const DEVICES = [
  "mara.phone", "mara.laptop", "lia.phone", "lia.laptop", "sami.phone", "sami.laptop", "noa.phone", "noa.desktop",
] as const;
export type DeviceAlias = (typeof DEVICES)[number];
const KIND: Record<string, string> = {
  "lia.laptop": "laptop", "mara.phone": "iPhone", "mara.laptop": "laptop", "lia.phone": "Android phone", "sami.phone": "Android phone",
  "sami.laptop": "laptop", "noa.phone": "iPhone", "noa.desktop": "computer",
};
const SHORT: Record<string, string> = { phone: "phone", laptop: "laptop", desktop: "computer" };

export const personOf = (device: string) => device.split(".")[0] ?? device;
export const nameOf = (person: string) => PEOPLE[person]?.name ?? person.replace("traveller-", "Traveller ");
/** "Lia’s phone". */
export const deviceName = (device: string) =>
  `${nameOf(personOf(device))}’s ${SHORT[device.split(".")[1] ?? ""] ?? "device"}`;
export const deviceKind = (device: string) => KIND[device] ?? "phone";
export const chatName = (chat: string) =>
  chat === "platform-six" ? "Platform six" : chat === "rush-hour" ? "Rush hour" : chat === "notice-board" ? "Notice board" : nameOf(chat);

export const WORDS: Record<string, string> = {
  "under-the-clock": "Still meeting under the clock?",
  "nearly-there": "Nearly there.",
  "platform-4": "They moved us to platform 4.",
  "see-you": "I see you!",
  "save-a-seat": "Save me a seat?",
  "coffee": "Coffee’s on me.",
  "which-end": "Which end of the train?",
  "last-door": "Last door, by the bikes.",
  "ok": "On my way.",
  "platform-sign": "Photo",
  "voice-note": "Voice note",
  "typed": "(words someone typed; they aren’t in the link)",
  "campaign": "…",
  "probe": "…",
};
/** What the visitor typed, by fixture name. It never leaves this page: not in a link, not in an
 * export, and the engine only ever sees the name. */
const drafts = new Map<string, string>();
export const MOST_LETTERS = 280;
export function draft(text: string): string {
  const name = `draft-${drafts.size + 1}`;
  drafts.set(name, text.slice(0, MOST_LETTERS));
  return name;
}
export const isDraft = (fixture: string) => fixture.startsWith("draft-");
export const forgetDrafts = () => drafts.clear();
/** What people say when what they say doesn't matter: always the same for the same message. */
const CHATTER = ["Which carriage?", "I’m by the stairs.", "Anyone got a charger?", "Two minutes.", "It’s packed in here.", "Left side doors.", "Did you get a seat?", "Running!", "Wrong escalator.", "See you at the top.", "Hold the door.", "Is this the slow one?", "Bring the umbrella.", "By the flower stall.", "Next stop.", "Can’t hear a thing."];
const chatter = (id: string) => CHATTER[[...id].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 9973, 7) % CHATTER.length] ?? "";
const ANYTHING = new Set(["campaign", "campaign-edit", "probe"]);
export const words = (fixture: string, id?: string) =>
  drafts.get(fixture) ?? (id && ANYTHING.has(fixture) ? chatter(id) : undefined) ?? WORDS[fixture] ?? (isDraft(fixture) ? "(a message someone typed; its words aren’t in the link)" : "…");
/** What each person would say next. */
export const REPLIES: Record<string, string[]> = {
  mara: ["platform-4", "which-end", "coffee", "ok"],
  lia: ["see-you", "last-door", "save-a-seat", "nearly-there"],
  sami: ["under-the-clock", "coffee", "ok", "which-end"],
  noa: ["save-a-seat", "ok", "coffee", "under-the-clock"],
};
