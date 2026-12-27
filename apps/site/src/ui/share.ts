// A run in a link: the preset, the seed and the commands, and nothing else. It lives in the part
// of the address that a browser never sends. The engine's own parser checks it before it runs.
import type { Scenario } from "../engine/types";
import { isDraft } from "../story/cast";

const VERSION = "r1.";
const MOST_LINK = 12_000;
const MOST_TEXT = 96_000;

async function pipe(bytes: Uint8Array<ArrayBuffer>, by: CompressionStream | DecompressionStream, most: number): Promise<Uint8Array<ArrayBuffer>> {
  const out: Uint8Array[] = [];
  let size = 0;
  const reader = new Blob([bytes]).stream().pipeThrough(by).getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > most) {
      await reader.cancel();
      throw new Error("this link holds more than a run can");
    }
    out.push(value);
  }
  const all = new Uint8Array(size);
  let at = 0;
  for (const p of out) {
    all.set(p, at);
    at += p.length;
  }
  return all;
}

/** Words the visitor typed are never in a link: their place is taken by a prepared text. */
export function withoutWords(s: Scenario): { scenario: Scenario; left: number } {
  let left = 0;
  const actions = s.actions.map((a) => {
    if (!("fixture" in a) || !isDraft(a.fixture)) return a;
    left++;
    return { ...a, fixture: "typed" };
  });
  return { scenario: { ...s, id: "shared-run", actions }, left };
}
export async function encode(s: Scenario): Promise<string> {
  const { schema, id, seed, world, actions, finish } = s;
  const bytes = new TextEncoder().encode(JSON.stringify({ schema, id, seed, world, actions, finish }));
  const packed = await pipe(bytes, new CompressionStream("deflate-raw"), MOST_TEXT);
  let raw = "";
  for (const b of packed) raw += String.fromCharCode(b);
  const link = VERSION + btoa(raw).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
  if (link.length > MOST_LINK) throw new Error("this run has too many commands for a link; export it instead");
  return link;
}
/** Reads a link. Says in words why it can't. */
export async function decode(fragment: string): Promise<Scenario> {
  if (!/^r\d+\./.test(fragment)) throw new Error("this isn’t a run");
  if (!fragment.startsWith(VERSION)) throw new Error("this link was made by another version of the simulator");
  if (fragment.length > MOST_LINK) throw new Error("this link is too long");
  const data = fragment.slice(VERSION.length);
  if (!/^[\w-]+$/.test(data)) throw new Error("this link is damaged");
  try {
    const raw = atob(data.replaceAll("-", "+").replaceAll("_", "/"));
    const text = new TextDecoder("utf-8", { fatal: true }).decode(await pipe(Uint8Array.from(raw, (c) => c.charCodeAt(0)), new DecompressionStream("deflate-raw"), MOST_TEXT));
    const v = JSON.parse(text) as Scenario;
    if (typeof v !== "object" || v === null || !Array.isArray(v.actions)) throw new Error("shape");
    return v;
  } catch (e) {
    if (e instanceof Error && e.message.startsWith("this link")) throw e;
    throw new Error("this link is damaged");
  }
}
