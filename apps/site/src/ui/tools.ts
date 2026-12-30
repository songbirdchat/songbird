// The attendant's tray: four things to do to a device, drawn as things. A tool is picked up and
// put on a device, or a device is picked first and the same words are in its panel.
import type { Command, DeviceView, Snapshot } from "../engine/types";
import { deviceName } from "../story/cast";
import { SERVICES } from "../story/tell";
import { INK } from "../stage/set";

export type ToolId = "punch" | "lever" | "watch" | "switch";
export interface Choice {
  name: string;
  note?: string;
  commands: Command[];
}
export interface Tool {
  id: ToolId;
  name: string;
  verb: string;
  hint: string;
  art: string;
  choices(s: Snapshot, d: DeviceView | "service"): Choice[];
}
const ink = `stroke="${INK}" stroke-width="3.200" stroke-linejoin="round" stroke-linecap="round"`;
const arm = (d: DeviceView, hook: "before_mailbox_ack_apply" | "before_send_reply", effect: "drop" | "drop_and_disconnect"): Command => ({ op: "arm", hook, device: d.alias, times: 1, effect });
export const linkOf = (d: DeviceView, x: Partial<{ latency_ms: number; jitter_ms: number; loss_percent: number; kbps: number }>): Command =>
  ({ op: "link", device: d.alias, latency_ms: d.link.latency_ms, jitter_ms: d.link.jitter_ms, loss_percent: d.link.loss_percent, kbps: d.link.kbps, ...x });

export const TOOLS: Tool[] = [
  {
    id: "punch", name: "Ticket punch", verb: "Lose a confirmation", hint: "Pick the device whose next confirmation gets lost.",
    art: `<path d="M10 40C6 34 10 26 18 26H40V38H22C16 38 14 44 10 40Z" fill="#C2552D" ${ink}/><path d="M12 22C10 14 18 10 24 12L44 20 40 30 20 26C16 26 13 26 12 22Z" fill="#E27C45" ${ink}/><path d="M38 14H52V44H38Z" fill="#C9C2DC" ${ink}/><path d="M38 25H46V33H38Z" fill="#FFF6E4" ${ink}/><circle cx="34" cy="24" r="3" fill="#F2C35B" ${ink}/>`,
    choices: (_s, d) => d === "service" ? [] : [
      { name: `“Saved it”, from ${deviceName(d.alias)}`, note: "It told the service what it has. Nobody hears, and the connection drops. For direct messages.", commands: [arm(d, "before_mailbox_ack_apply", "drop_and_disconnect")] },
      { name: `“Stored it”, to ${deviceName(d.alias)}`, note: "The service answers its next message, and the answer gets lost.", commands: [arm(d, "before_send_reply", "drop")] },
    ],
  },
  {
    id: "lever", name: "Signal lever", verb: "Cut or restore the signal", hint: "Pick the device that loses its signal, or gets it back.",
    art: `<path d="M12 46H50V54H12Z" fill="#6A4B7E" ${ink}/><path d="M20 46C20 34 42 34 42 46Z" fill="#8D6AA0" ${ink}/><path d="M29 40 38 14 43 16 35 42Z" fill="#C9C2DC" ${ink}/><circle cx="42" cy="12" r="7" fill="#C2552D" ${ink}/>`,
    choices: (_s, d) => d === "service" ? [] : [{ name: d.signal ? "Cut the signal" : "Bring the signal back", commands: [{ op: d.signal ? "disconnect" : "reconnect", device: d.alias }] }],
  },
  {
    id: "watch", name: "Pocket watch", verb: "Slow the traffic", hint: "Pick the device whose messages take longer.",
    art: `<path d="M27 12h8v6h-8z" fill="#F2C35B" ${ink}/><circle cx="31" cy="9" r="5" fill="none" ${ink}/><circle cx="31" cy="36" r="19" fill="#F2C35B" ${ink}/><circle cx="31" cy="36" r="13.500" fill="#FFF6E4" ${ink}/><path d="M31 27V36L37 40" fill="none" ${ink}/>`,
    choices: (_s, d) => d === "service" ? [] : [
      { name: "Slow", note: "0.6 seconds each way", commands: [linkOf(d, { latency_ms: 600, jitter_ms: 150 })] },
      { name: "Very slow", note: "2 seconds each way", commands: [linkOf(d, { latency_ms: 2000, jitter_ms: 500 })] },
      { name: "As usual", commands: [linkOf(d, { latency_ms: 40, jitter_ms: 15, loss_percent: 0, kbps: 20_000 })] },
    ],
  },
  {
    id: "switch", name: "Power switch", verb: "Close or restart", hint: "Pick a device to close its app, or the signal box to stop a service.",
    art: `<rect x="12" y="8" width="38" height="46" rx="7" fill="#4B3FA8" ${ink}/><path d="M24 20h14v22H24z" fill="#2B1F4F" ${ink}/><path d="M26 14h10l2 18H24z" fill="#A99CF2" ${ink}/><circle cx="19" cy="47" r="2.500" fill="#F2C35B"/><circle cx="43" cy="47" r="2.500" fill="#4CD486"/>`,
    choices: (s, d) => d === "service"
      ? (["delivery", "store", "objects", "push", "media"] as const).map((k) => ({ name: `${s.services[k] ? "Stop" : "Start"} ${SERVICES[k]?.toLowerCase()}`, commands: [{ op: "service", service: k, up: !s.services[k] }] satisfies Command[] }))
      : d.app === "stopped" ? [{ name: "Start the app", commands: [{ op: "start", device: d.alias }] }]
      : [{ name: "Close the app by force", note: "What it hadn’t saved is gone.", commands: [{ op: "crash", device: d.alias }] },
        ...(d.app === "suspended" && d.signal && d.alias.endsWith(".phone") ? [{ name: "Let it look by itself", note: "Phones allow that a few times a day.", commands: [{ op: "look", device: d.alias }] satisfies Command[] }] : []),
        ...(d.app === "running" && !d.behind && !d.alias.endsWith(".phone") ? [{ name: "Put it behind other windows", note: "It stays connected.", commands: [{ op: "background", device: d.alias }] satisfies Command[] }] : []),
        d.app === "suspended" || d.behind ? { name: "Open the app", commands: [{ op: "resume", device: d.alias }] } : { name: "Put the app away", note: "It closes its connection properly.", commands: [{ op: "suspend", device: d.alias }] }],
  },
];
