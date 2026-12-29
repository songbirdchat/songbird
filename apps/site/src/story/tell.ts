// Turns what the engine observed into words. It counts events; it never works out what should
// have happened.
import type { DeviceView, MessageView, SimEvent, Snapshot } from "../engine/types";
import { list, plural, span } from "../ui/dom";
import { chatName, deviceName, nameOf, personOf, words } from "./cast";

const D = (e: SimEvent) => deviceName(e.device ?? e.actor);
const A = (e: SimEvent) => (e.actor.includes(".") ? deviceName(e.actor) : e.actor === "log" ? "The group’s log" : e.actor === "store" ? "The store" : e.actor === "media" ? "The call service" : "The service");
/** What an item is, for someone who can see the endpoints. */
export function thing(item: string | undefined): string {
  if (!item) return "something";
  const [id = "", part] = item.split(":");
  if (part === "receipt") return "a receipt";
  if (part === "offer") return "the call’s offer";
  if (part === "retire") return "word of the removed device";
  if (part?.startsWith("epoch")) return item.includes(":keys") || item.includes(":welcome") ? "keys for the group" : "the change of members";
  if (["hang-up", "answer", "decline", "busy", "here", "over"].includes(part ?? "")) return "word about the call";
  if (part) return "a small update";
  return `“${short(id)}”`;
}
let TEXT = new Map<string, string>();
export const know = (m: Map<string, string>) => (TEXT = m);
function short(id: string) {
  const w = words(TEXT.get(id) ?? "", id);
  return w === "…" ? id : w.length > 34 ? `${w.slice(0, 32)}…` : w;
}
const WHY: Record<string, string> = {
  disconnect: "The signal is cut", reconnect: "The signal is back", suspend: "The app is put away", resume: "The app is opened", background: "The app goes behind other windows", look: "The phone lets the app look by itself", crash: "The app is closed by force", start: "The app is started",
  stall: "The app stops listening", send: "A message is written", send_file: "A photo is sent", remove: "Someone is taken out of the group", add: "Someone is let into the group", heal: "Every fault is taken away",
  link: "The connection changes", arm: "A fault is set", service: "A service is switched", open: "A chat is opened", close: "A chat is closed", read_receipts: "Read receipts are switched", review: "The author decides",
  react: "Someone reacts", edit: "A message is changed", play: "A voice note is played", alter_file: "Someone changes the stored file", link_device: "A device is linked", revoke: "A device is removed", invite: "A device is let into the group",
  directory: "Device lists take longer", call: "Someone calls", answer: "Someone answers", hang_up: "Someone hangs up", mute: "A microphone is switched", camera: "A camera is switched", switch_here: "The call moves to another device",
};
/** One plain sentence for each kind of event. */
export const LINES: Record<string, (e: SimEvent) => string> = {
  command: (e) => `${WHY[e.outcome ?? ""] ?? "You did something"}${e.device?.includes(".") ? `: ${deviceName(e.device)}` : e.device ? `: ${nameOf(e.device)}` : ""}.`,
  healed: () => "Everything works again. What was waiting still waits, and goes on by itself.",
  hook_armed: (e) => `A fault waits for ${D(e)}.`,
  hook_hit: (e) => `The fault happens${e.device ? ` to ${deviceName(e.device)}` : ""}.`,
  submitted: (e) => `${A(e)} keeps ${thing(e.item)} and shows it as sending.`,
  request_sent: (e) => `${A(e)} sends ${thing(e.item)}${(e.n ?? 1) > 1 ? `, try ${e.n}` : ""}.`,
  request_lost: (e) => `${thing(e.item)[0]?.toUpperCase()}${thing(e.item).slice(1)} or its answer is lost on the way.`,
  accepted: (e) => `${A(e)} knows that ${thing(e.item)} is stored.`,
  send_refused: (e) => (e.outcome === "waits" ? `${A(e)} will try ${thing(e.item)} again later.` : `${A(e)} can’t send ${thing(e.item)}.`),
  sealed_again: (e) => `The group changed: ${A(e)} seals ${thing(e.item)} again, for its members now.`,
  received: (e) => `${thing(e.item)[0]?.toUpperCase()}${thing(e.item).slice(1)} reaches ${D(e)}.`,
  repeat_dropped: (e) => `${A(e)} drops something it was already given.`,
  copy_dropped: (e) => `${A(e)} has ${thing(e.item)} already. No second bubble.`,
  saved: (e) => `${A(e)} saves ${thing(e.item)}.`,
  shown: (e) => `${thing(e.item)[0]?.toUpperCase()}${thing(e.item).slice(1)} appears on ${D(e)}.`,
  discarded: (e) => `${A(e)} lets go of ${thing(e.item)}: it has nobody to go to.`,
  ack_sent: (e) => `${A(e)} tells the service what it has saved.`,
  receipt_sent: (e) => `${A(e)} tells the author: ${e.outcome}.`,
  receipt_applied: (e) => `${A(e)} hears that ${nameOf(e.device ?? "")} has it: ${e.outcome}.`,
  status: (e) => `On ${D(e)}, ${thing(e.item)} is now ${e.outcome}.`,
  opened: (e) => `${A(e)} opens ${e.chat ? chatName(e.chat) : "a chat"}.`,
  applied: (e) => `${A(e)} reads place ${e.seq} of the group’s log.`,
  held: (e) => `Someone joined after ${thing(e.item)} was written. ${A(e)} waits for its author.`,
  approved: (e) => `The author sends ${thing(e.item)} to everyone who is in now.`,
  awaits_keys: (e) => `${A(e)} read that the group changed, and waits for the new keys.`,
  missed: (e) => (e.outcome === "certain" ? `${A(e)} finds that messages were thrown away before it read them, and says so in the chat.` : `${A(e)} was away for so long that messages may be missing, and says so in the chat.`),
  group_changed: (e) => `${nameOf(personOf(e.device ?? ""))} is ${e.outcome === "added" ? "in" : "out of"} the group from here on.`,
  epoch_seen: (e) => `${A(e)} knows the group’s new members.`,
  reacted: (e) => `${nameOf(personOf(e.device ?? e.actor))}’s heart on ${thing(e.item)} shows on ${deviceName(e.actor)}.`,
  edited: (e) => `${thing(e.item)[0]?.toUpperCase()}${thing(e.item).slice(1)} has new words on ${D(e)}.`,
  played: (e) => `${A(e)} plays ${thing(e.item)}.`,
  upload_started: (e) => `${A(e)} starts sending the photo${(e.n ?? 0) > 0 ? `, from part ${e.n}` : ""}.`,
  part_stored: (e) => `Part ${e.seq} of ${e.n} is stored, sealed.`,
  upload_done: (e) => `The whole photo is up. ${A(e)} sends the message with its key now.`,
  download_started: (e) => `${A(e)} fetches the photo.`,
  file_opened: (e) => `${A(e)} has the whole photo, unchanged, and shows it.`,
  file_refused: (e) => `${A(e)} doesn’t show the photo: it was ${e.outcome === "gone" ? "gone" : "changed on the way"}.`,
  transfer_lost: (e) => `The photo stops half way on ${D(e)}.`,
  file_deleted: () => "Every device has the photo. The service deletes its copy.",
  file_altered: () => "Someone changes the stored photo.",
  list_signed: (e) => `${A(e)} signs a new list of devices: ${deviceName(e.device ?? "")} is ${e.outcome === "linked" ? "on it" : "off it"}.`,
  list_in_force: (e) => `The sending service now goes by ${nameOf(e.device ?? "")}’s new list.`,
  list_refused: (e) => `The service refuses ${thing(e.item)}: it names other devices than the list. Nothing was stored.`,
  list_read: (e) => `${A(e)} reads ${nameOf(e.device ?? "")}’s current list of devices.`,
  keys_published: (e) => `Others can write to ${D(e)} now.`,
  signed_out: (e) => `${D(e)} learns that it was removed, and signs out.`,
  address_kept: () => `The service keeps a sealed address for one phone in this group. It can’t tell which phone.`,
  push_sent: (e) => `A wake-up goes to ${D(e)}. It says nothing else.`,
  woken: (e) => `${A(e)} wakes for a moment and takes in what waited.`,
  looked: (e) => `${A(e)} looks at its groups by itself. Nothing woke it.`,
  behind: (e) => `${A(e)} is behind other windows. It stays connected, and looks at each group about once a minute.`,
  call_started: (e) => `${A(e)} calls.`,
  call_ringing: (e) => `${A(e)} rings.`,
  call_too_late: (e) => `The call’s offer came too late. ${A(e)} doesn’t ring.`,
  call_answered: (e) => `${A(e)} answers.`,
  call_ended: (e) => `The call is over on ${D(e)}${ENDED[e.outcome ?? ""] ? `: ${ENDED[e.outcome ?? ""]}` : ""}.`,
  room_joined: (e) => `${D(e)} is in the call.`,
  room_left: (e) => `${D(e)} has left the call.`,
  room_closed: () => "The call’s room is closed for good.",
  media_flows: (e) => `${deviceName(e.actor)} gets new sound and pictures of ${nameOf(personOf(e.device ?? ""))}.`,
  media_stalled: (e) => `Nothing new of ${nameOf(personOf(e.device ?? ""))} comes to ${deviceName(e.actor)}. The last picture stays.`,
  media_switched: (e) => ({ camera_on: `${A(e)} turns its camera on.`, camera_off: `${A(e)} turns its camera off.`, muted: `${A(e)} mutes itself.`, unmuted: `${A(e)} can be heard again.` })[e.outcome ?? ""] ?? `${A(e)} switches something.`,
  call_moved: (e) => `${A(e)} carries the call on.`,
  route_down: (e) => `${D(e)} has no signal.`,
  route_up: (e) => `${D(e)} has a signal again.`,
  dialing: (e) => `${A(e)} connects.`,
  connected: (e) => `${A(e)} is connected.`,
  disconnected: (e) => `${A(e)} notices that its connection is gone.`,
  suspended: (e) => `${A(e)} is put away.`,
  crashed: (e) => `The app on ${D(e)} is closed by force. What it hadn’t saved is gone.`,
  started: (e) => `The app on ${D(e)} is open.`,
  stored: (e) => `The store has ${thing(e.item)}: one sealed copy for each of ${plural(e.n ?? 1, "device")}.`,
  queued: (e) => `${D(e)}’s copy has number ${e.seq}.`,
  replayed: (e) => `The service knows this send already. It stores nothing new for ${thing(e.item)}.`,
  rejected: (e) => `The service can’t take ${thing(e.item)} now.`,
  replied: (e) => `The service answers ${D(e)}.`,
  waiting: (e) => `${D(e)} isn’t connected. Its copy waits.`,
  gap: (e) => `A notice for ${D(e)} came out of turn. Its session reads the mailbox instead.`,
  notice_repeat: (e) => `A notice for ${D(e)} came twice. Nothing is sent again.`,
  lagged: (e) => `Too many notices for ${D(e)}. Its session reads the mailbox instead.`,
  drain: (e) => `The service reads what waits for ${D(e)}.`,
  offered: (e) => `The service hands ${thing(e.item)} to ${D(e)}.`,
  offer_lost: (e) => `${thing(e.item)[0]?.toUpperCase()}${thing(e.item).slice(1)} never reaches ${D(e)}.`,
  ack_applied: (e) => `The service deletes what ${D(e)} has saved.`,
  ack_lost: (e) => `What ${D(e)} said it saved never reaches the service.`,
  ack_refused: (e) => `${D(e)} confirms more than it was sent. The connection is closed.`,
  expired: (e) => `${plural(e.n ?? 1, "message")} for ${D(e)} waited too long and ${(e.n ?? 1) === 1 ? "is" : "are"} gone.`,
  session_open: (e) => `The service has a session with ${D(e)}.`,
  session_closed: (e) => `The session with ${D(e)} ends.`,
  late_connection: (e) => `An older connection of ${D(e)} comes too late, and is closed.`,
  appended: (e) => `The group’s log has ${thing(e.item)} at place ${e.seq}.`,
  slot_taken: (e) => `Place ${e.seq} is taken. ${thing(e.item)[0]?.toUpperCase()}${thing(e.item).slice(1)} has to try the next.`,
  service_down: (e) => `${SERVICES[e.actor] ?? "A service"} stops.`,
  service_up: (e) => `${SERVICES[e.actor] ?? "A service"} runs again.`,
};
const ENDED: Record<string, string> = {
  hung_up: "it was hung up", missed: "nobody answered here", no_answer: "nobody answered", declined: "it was declined", answered_elsewhere: "it was answered on another device", members_changed: "the group’s members changed",
  busy: "they are on another call", moved: "it goes on on another device", failed: "the connection didn’t come about", lost: "the connection was gone too long",
};
export const SERVICES: Record<string, string> = { delivery: "The delivery service", store: "The message store", objects: "The photo store", push: "Wake-ups", media: "The call relay" };
export const ended = (how: string) => ENDED[how] ?? how.replaceAll("_", " ");
export const line = (e: SimEvent) => LINES[e.kind]?.(e) ?? e.kind;

/** The events worth a mark on the timeline. */
export const MARKS: Record<string, string> = {
  command: "do", submitted: "msg", shown: "msg", route_down: "bad", route_up: "good", hook_hit: "bad", request_lost: "bad", offer_lost: "bad", crashed: "bad", signed_out: "bad", group_changed: "do", held: "bad",
  call_ringing: "call", call_answered: "call", call_ended: "call", media_stalled: "bad", file_opened: "good", file_refused: "bad", list_in_force: "do",
};

export interface Count {
  attempts: number;
  stored: number;
  offers: number;
  shown: number;
  copies: Map<string, number>;
  dropped: number;
}
/** What one message took: counted, not inferred. */
export function count(events: SimEvent[], id: string): Count {
  const c: Count = { attempts: 0, stored: 0, offers: 0, shown: 0, copies: new Map(), dropped: 0 };
  for (const e of events) {
    if (e.item !== id) continue;
    if (e.kind === "request_sent") c.attempts++;
    else if (e.kind === "stored" || e.kind === "appended") c.stored++;
    else if (e.kind === "offered") c.offers++;
    else if (e.kind === "copy_dropped") c.dropped++;
    else if (e.kind === "shown") {
      c.shown++;
      c.copies.set(e.actor, (c.copies.get(e.actor) ?? 0) + 1);
    }
  }
  return c;
}
/** A message as its author's devices know it. */
export function own(s: Snapshot, id: string): { m: MessageView; d: DeviceView } | undefined {
  for (const d of s.devices) {
    const m = d.messages.find((x) => x.id === id);
    if (m && personOf(m.author) === d.person && m.status !== null) return { m, d };
  }
  return undefined;
}
export const behind = (d: DeviceView) => Object.values(d.groups).reduce((n, x) => n + (x.member ? x.behind : 0), 0) + d.waiting_total;

/** One sentence about how things stand, for the strip under the picture. */
export function now(s: Snapshot, events: SimEvent[], follow: string | undefined): string {
  const off = s.devices.filter((d) => d.linked && !d.signal);
  const down = (Object.entries(s.services) as [string, unknown][]).filter(([k, v]) => v === false && SERVICES[k]).map(([k]) => SERVICES[k] ?? "");
  const held = s.devices.find((d) => d.held.length);
  if (held) return `Someone joined after ${nameOf(held.person)} wrote that. It waits for ${nameOf(held.person)} to decide whether they may read it too.`;
  const calls = s.devices.filter((d) => d.call);
  if (calls.length) {
    const ringing = calls.filter((d) => d.call?.phase === "incoming");
    const stuck = calls.flatMap((d) => (d.call?.tiles ?? []).filter((t) => !t.flowing).map((t) => ({ d, t })));
    const lost = calls.filter((d) => d.call?.reconnecting);
    if (lost[0]) return `${deviceName(lost[0].alias)} has lost the call for ${span(s.now - (stuck[0]?.t.since ?? s.now))}. The others go on. What is said now, it will never hear.`;
    if (ringing.length) return `${list([...new Set(ringing.map((d) => deviceName(d.alias)))])} ${ringing.length === 1 ? "is" : "are"} ringing.`;
    const inside = calls.filter((d) => d.call?.phase === "connected");
    if (inside.length > 1) return `${list([...new Set(inside.map((d) => nameOf(d.person)))])} are on the call.`;
    return `${deviceName(calls[0]!.alias)} waits for an answer.`;
  }
  if (down.length) return `${list(down)} ${down.length === 1 && !down[0]?.startsWith("Wake") ? "is" : "are"} out. Phones keep what they can’t hand over.`;
  if (off.length === s.devices.filter((d) => d.linked).length) return "Nobody has a signal. What people write waits on their own devices.";
  const file = s.devices.flatMap((d) => d.messages.map((m) => ({ d, m }))).find((x) => x.m.file?.state === "uploading" || x.m.file?.state === "downloading");
  if (file) return file.m.file?.state === "uploading" ? `${deviceName(file.d.alias)} has sent ${file.m.file.done} of ${file.m.file.total} parts of the photo.` : `${deviceName(file.d.alias)} is fetching the photo.`;
  if (off[0]) {
    const n = behind(off[0]);
    const who = off.length === 1 ? deviceName(off[0].alias) : plural(off.length, "device");
    if (off.length === 1 && off[0].outbox.some((x) => !x.includes(":"))) return `${who} has no signal. What it wrote waits there.`;
    return n ? `${who} ${off.length === 1 ? "has" : "have"} no signal. ${plural(n, "thing")} to catch up on so far.` : `${who} ${off.length === 1 ? "has" : "have"} no signal. Nothing has been missed yet.`;
  }
  const f = follow ? own(s, follow) : undefined;
  if (f) {
    const c = count(events, f.m.id);
    const st = f.m.status;
    const tail = c.attempts > 1 ? ` It took ${c.attempts} tries, and everyone sees it once.` : "";
    const others = [...c.copies.keys()].filter((d) => personOf(d) !== f.d.person).length;
    if (st === "sending" && others) return `${deviceName(f.d.alias)} hasn’t heard back, so it still shows a clock. ${plural(others, "device")} ${others === 1 ? "has" : "have"} the message already. After 20 seconds it looks for itself.`;
    if (st === "sending") return `${deviceName(f.d.alias)} is sending. It hasn’t heard back yet.`;
    if (st === "failed") return `${deviceName(f.d.alias)} couldn’t send it.`;
    if (st === "sent") {
      const wait = f.m.info.filter(([, r]) => !r).map(([p]) => nameOf(p));
      return wait.length ? `Sent. No word from ${list(wait)} yet.${tail}` : `Sent.${tail}`;
    }
    if (st === "delivered") return `Delivered: everyone in the chat has it on a device of theirs.${tail}`;
    if (st === "read") return `Read by everyone in the chat.${tail}`;
    if (st === "played") return "Played.";
  }
  const slow = s.devices.find((d) => d.stalled);
  if (slow) return `${deviceName(slow.alias)} has stopped listening. The others don’t notice.`;
  const away = s.devices.find((d) => d.linked && d.app !== "running" && !d.pass);
  if (away) return `The app on ${deviceName(away.alias)} is ${away.app === "stopped" ? "closed" : "put away"}.`;
  return "Everyone is connected, and nothing is waiting.";
}
