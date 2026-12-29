// The shapes crates/sim-core and crates/sim-checks serialize. `tests/shapes.mjs` compares them
// with what the engine really gives.
export type Command =
  | { op: "disconnect" | "reconnect" | "suspend" | "resume" | "crash" | "start" | "close" | "background" | "look"; device: string }
  | { op: "stall"; device: string; on: boolean }
  | { op: "send"; from: string; to: string; fixture: string; id: string }
  | { op: "send_file"; from: string; to: string; fixture: string; id: string; bytes: number }
  | { op: "alter_file"; id: string }
  | { op: "react"; device: string; id: string; reaction: string }
  | { op: "edit"; device: string; id: string; fixture: string }
  | { op: "play"; device: string; id: string }
  | { op: "link_device" | "revoke"; by: string; device: string }
  | { op: "invite"; by: string; group: string; device: string }
  | { op: "directory"; lag_ms: number }
  | { op: "call"; from: string; to: string; video: boolean; id: string }
  | { op: "answer" | "hang_up" | "switch_here"; device: string }
  | { op: "mute" | "camera"; device: string; on: boolean }
  | { op: "open"; device: string; chat: string }
  | { op: "read_receipts"; person: string; on: boolean }
  | { op: "remove" | "add"; by: string; group: string; person: string }
  | { op: "review"; device: string; id: string; send: boolean }
  | { op: "link"; device: string; latency_ms: number; jitter_ms: number; loss_percent: number; kbps?: number }
  | { op: "arm"; hook: Hook; device: string; covers?: string; times: number; effect: Effect; delay_ms?: number }
  | { op: "service"; service: ServiceName; up: boolean }
  | { op: "heal" };

export type ServiceName = "delivery" | "store" | "objects" | "push" | "media";
export type Hook =
  | "before_mailbox_ack_apply"
  | "before_store_commit"
  | "before_send_reply"
  | "before_router_notice"
  | "before_local_save"
  | "after_local_save";
export type Effect = "drop" | "drop_and_disconnect" | "crash" | "duplicate" | "delay" | "refuse";

export interface SimEvent {
  id: number;
  parents: number[];
  t: number;
  kind: string;
  actor: string;
  device?: string;
  item?: string;
  chat?: string;
  seq?: number;
  n?: number;
  outcome?: string;
}
export type Status = "sending" | "failed" | "sent" | "delivered" | "read" | "played";
export interface MessageView {
  id: string;
  chat: string;
  author: string;
  fixture: string;
  sent: number;
  shown: number;
  read: boolean;
  file?: { state: "uploading" | "ready" | "downloading" | "refused" | "gone"; done: number; total: number };
  reactions?: [person: string, how: string][];
  edited?: boolean;
  played?: boolean;
  status: Status | null;
  info: [string, string | null][];
}
export interface GroupView {
  members: string[];
  epoch: number;
  member: boolean;
  read_up_to: number;
  behind: number;
  missing?: "certain" | "possible";
}
export interface Tile {
  device: string;
  flowing: boolean;
  since: number;
  muted: boolean;
  camera: boolean;
}
export interface CallView {
  id: string;
  chat: string;
  phase: "calling" | "ringing" | "incoming" | "connecting" | "connected";
  video: boolean;
  muted: boolean;
  camera: boolean;
  since: number | null;
  reconnecting: boolean;
  tiles: Tile[];
}
export interface DeviceView {
  alias: string;
  person: string;
  platform: "iphone" | "android" | "laptop" | "desktop";
  app: "running" | "suspended" | "stopped";
  signal: boolean;
  connected: boolean;
  stalled: boolean;
  open: string | null;
  link: { latency_ms: number; jitter_ms: number; loss_percent: number; kbps: number };
  pass: boolean;
  behind: boolean;
  linked: boolean;
  call: CallView | null;
  elsewhere: [call: string, device: string] | null;
  calls: [call: string, how: string, t: number][];
  knows: Record<string, string[]>;
  messages: MessageView[];
  outbox: string[];
  held: string[];
  groups: Record<string, GroupView>;
  waiting: { seq: number; item: string; since: number }[];
  waiting_total: number;
}
export interface Snapshot {
  now: number;
  events: number;
  devices: DeviceView[];
  services: { delivery: boolean; store: boolean; objects: boolean; push: boolean; media: boolean; list_lag_ms: number; files: number; sessions: number; waiting: number };
  faults: { hook: Hook; device: string; effect: Effect; covers: string | null; left: number }[];
  read_receipts: Record<string, boolean>;
}
export interface ServiceView {
  mailboxes: { device: number; envelopes: { seq: number; stored_at: number }[] }[];
  sessions: { device: number; sent: number; acked: number }[];
  logs: { group: number; epoch: number; entries: { seq: number; stored_at: number }[] }[];
  objects: { object: number; bytes: number; stored_at: number; due: number }[];
  rooms: { room: number; participants: number }[];
}
export interface Finding {
  invariant: string;
  event: number | null;
  actor: string;
  item: string | null;
  expected: string;
  actual: string;
  history: number[];
}
export interface Report {
  outcome: "passed" | "failed" | "blocked" | "inconclusive" | "cancelled" | "unsupported";
  because: string;
  findings: Finding[];
  checks: { invariant: string; checked: number; broken: number }[];
  counts: Record<string, number>;
}
export interface Capabilities {
  interface: number;
  engine: number;
  scenario_schema: number;
  components: { name: string; mode: "shared_rust" | "simulated" | "unavailable" | "recorded"; source: string; note: string }[];
  invariants: { id: string; says: string }[];
}
export interface Scenario {
  schema: number;
  id: string;
  seed: string;
  world: string;
  actions: ({ at_ms: number } & Command)[];
  finish: { heal_after_hook?: boolean; drain_budget_ms?: number; max_events: number };
  expect?: Record<string, number>;
}
