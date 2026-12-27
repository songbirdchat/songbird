import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { defineConfig, type Plugin } from "vite";

const root = import.meta.dirname;
const ORIGIN = "https://songbird.chat";
const part = (name: string) => readFileSync(join(root, "partials", `${name}.html`), "utf8").trim();

/** Every page: a folder with an index.html, and the page for what isn't there. */
function pages(dir = ""): string[] {
  const skip = new Set(["node_modules", "dist", "src", "public", "partials", "scripts", "tests"]);
  const here = existsSync(join(root, dir, "index.html")) ? [join(dir, "index.html")] : [];
  return here.concat(readdirSync(join(root, dir), { withFileTypes: true }).filter((d) => d.isDirectory() && !(dir === "" && skip.has(d.name))).flatMap((d) => pages(join(dir, d.name))));
}
function revision(): string {
  if (process.env.SONGBIRD_REVISION) return process.env.SONGBIRD_REVISION.slice(0, 12);
  try {
    const git = (...a: string[]) => execFileSync("git", ["-C", root, ...a], { encoding: "utf8" }).trim();
    return git("rev-parse", "--short=12", "HEAD") + (git("status", "--porcelain") ? "+changes" : "");
  } catch {
    return "unknown";
  }
}

/** `<!--#header-->` is replaced by the partial of that name; the current page is marked in the
 * menu, and every page gets its canonical address. */
const partials: Plugin = {
  name: "partials",
  transformIndexHtml: {
    order: "pre",
    handler(html, ctx) {
      const path = `/${ctx.path.replace(/^\//, "").replace(/index\.html$/, "")}`;
      return html.replace(/<!--#(\w+)-->/g, (_, name: string) => part(name))
        .replace("</title>", `</title>\n<link rel="canonical" href="${ORIGIN}${path}">\n<meta property="og:url" content="${ORIGIN}${path}">\n<meta property="og:type" content="website">\n<meta property="og:site_name" content="Songbird">\n<meta property="og:image" content="${ORIGIN}/share.png">\n<meta property="og:image:width" content="1200">\n<meta property="og:image:height" content="630">\n<meta property="og:image:alt" content="Four friends at a railway station, each with a phone">\n<meta name="twitter:card" content="summary_large_image">`)
        .replace(/<title>([^<]*)<\/title>/, (all, t: string) => `${all}\n<meta property="og:title" content="${t}">`)
        .replaceAll(`href="${path}"`, path === "/" ? `href="${path}"` : `href="${path}" aria-current="page"`);
    },
  },
};

export default defineConfig({
  root,
  appType: "mpa",
  plugins: [partials],
  define: { __BUILD__: JSON.stringify(revision()) },
  // The scenarios are read from where the command line reads them.
  server: { fs: { allow: [resolve(root, "../..")] } },
  build: {
    target: "es2023",
    rollupOptions: { input: [...pages(), "404.html"].filter((p) => !p.startsWith("gallery")) },
    assetsInlineLimit: 0,
    cssMinify: true,
    modulePreload: { polyfill: false },
  },
  worker: { format: "es" },
});
