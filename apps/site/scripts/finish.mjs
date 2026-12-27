// After the build: the sitemap, compressed copies, and a look at what is in the folder.
import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

const dist = fileURLToPath(new URL("../dist", import.meta.url));
const files = readdirSync(dist, { recursive: true }).map(String).filter((f) => statSync(join(dist, f)).isFile());
const wrong = [];
const pages = files.filter((f) => f.endsWith("index.html")).sort();
for (const f of files) {
  if (/gallery|evidence\/|\.map$/.test(f)) wrong.push(`${f} doesn’t belong in the site`);
  if (f.endsWith(".html")) {
    const html = readFileSync(join(dist, f), "utf8");
    // What the policy forbids would only fail in a browser.
    if (/<script(?![^>]*\bsrc=)[^>]*>\s*\S/.test(html)) wrong.push(`${f}: a script in the page`);
    if (/\sstyle="/.test(html)) wrong.push(`${f}: a style in the page`);
    for (const [, u] of html.matchAll(/(?:src|<link[^>]*href)="(https?:[^"]+)"/g)) if (!u.startsWith("https://songbird.chat/")) wrong.push(`${f}: loads ${u}`);
    for (const [, u] of html.matchAll(/<a[^>]*href="(\/[^"#]*)/g)) if (!files.includes(join(u.slice(1), u.endsWith("/") ? "index.html" : ""))) wrong.push(`${f}: links to ${u}, which isn’t there`);
  }
}
writeFileSync(join(dist, "sitemap.xml"), `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${pages.map((p) => `<url><loc>https://songbird.chat/${p.replace(/index\.html$/, "")}</loc></url>`).join("\n")}\n</urlset>\n`);
for (const f of files.filter((f) => /\.(html|js|css|wasm|svg|xml|json|txt|webmanifest)$/.test(f))) {
  const b = readFileSync(join(dist, f));
  writeFileSync(join(dist, `${f}.gz`), gzipSync(b, { level: 9 }));
  writeFileSync(join(dist, `${f}.br`), brotliCompressSync(b, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }));
}
const size = (re) => files.filter((f) => re.test(f)).reduce((n, f) => n + statSync(join(dist, `${f}.br`)).size, 0);
const say = (name, re, most) => {
  const kb = Math.round(size(re) / 1024);
  console.log(`${name}: ${kb} KB of ${most}, compressed`);
  if (kb > most) wrong.push(`${name} is over its budget`);
};
say("Scripts", /\.js$/, 150);
say("Styles", /\.css$/, 25);
say("The engine", /\.wasm$/, 320);
if (wrong.length) {
  console.error(wrong.join("\n"));
  process.exit(1);
}
console.log(`${pages.length} pages`);
