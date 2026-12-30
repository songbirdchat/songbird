// Serves dist/ the way a static host does, with the headers in public/_headers.
import { createServer } from "node:http";
import { existsSync, readFileSync, statSync } from "node:fs";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const dist = fileURLToPath(new URL("../dist", import.meta.url));
const port = Number(process.argv[2] ?? 5299);
const TYPES = { ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".svg": "image/svg+xml", ".png": "image/png", ".json": "application/json", ".xml": "application/xml", ".txt": "text/plain", ".webmanifest": "application/manifest+json" };
const rules = [];
for (const l of readFileSync(join(dist, "_headers"), "utf8").split("\n")) {
  if (/^\S/.test(l)) rules.push({ path: l.trim(), headers: [] });
  else if (l.trim()) rules.at(-1).headers.push(l.trim().split(/:\s(.*)/s).slice(0, 2));
}
createServer((q, r) => {
  const path = normalize(decodeURIComponent(new URL(q.url, "http://x").pathname));
  let file = join(dist, path.endsWith("/") ? `${path}index.html` : path), code = 200;
  if (!file.startsWith(dist) || !existsSync(file) || !statSync(file).isFile()) [file, code] = [join(dist, "404.html"), 404];
  const h = {};
  for (const x of rules) if (x.path === path || (x.path.endsWith("*") && path.startsWith(x.path.slice(0, -1)))) for (const [k, v] of x.headers) h[k] = v;
  // Plain HTTP on this machine.
  h["Content-Security-Policy"] = h["Content-Security-Policy"].replace("; upgrade-insecure-requests", "");
  delete h["Strict-Transport-Security"];
  h["Content-Type"] = TYPES[extname(file)] ?? "application/octet-stream";
  if (existsSync(`${file}.br`) && /\bbr\b/.test(q.headers["accept-encoding"] ?? "")) [file, h["Content-Encoding"]] = [`${file}.br`, "br"];
  r.writeHead(code, h).end(readFileSync(file));
}).listen(port, "127.0.0.1", () => console.log(`http://127.0.0.1:${port}/`));
