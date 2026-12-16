#!/usr/bin/env python3
"""Writes the open-source licences the iOS app ships (PL-12) to `Songbird/Support/licences.json`.

Everything the app links, each with its licence and the full texts its authors ship:

- every third-party crate the core (crates/songbird-ffi) builds for iOS, from `cargo metadata`
  (normal dependencies only; build tools and tests don't ship), with the LICENSE, COPYING and
  NOTICE files from each crate's source;
- libwebrtc (calls), with the LICENSE.md LiveKit's build carries (its third-party notices too);
- Lucide's icons (Icons.xcassets), with its ISC notice and the Feather MIT notice it carries.

Identical texts are kept once. Run from the repository root after the core's dependencies change
(after `scripts/fetch-libwebrtc.sh ios-device-arm64-release`), and commit the result:

    python3 apps/ios-native/scripts/gen-licences.py
"""
import hashlib
import json
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[3]
OUT = ROOT / "apps/ios-native/Songbird/Support/licences.json"
WEBRTC = ROOT / "target/libwebrtc/ios-device-arm64-release/LICENSE.md"

LUCIDE = """ISC License

Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2022 as part of Feather (MIT). All other copyright (c) for Lucide are held by Lucide Contributors 2022.

Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that the above copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

---

The MIT License (MIT) (for portions derived from Feather)

Copyright (c) 2013-2022 Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
"""

LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense)", re.I)


def crates():
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--filter-platform", "aarch64-apple-ios"],
            cwd=ROOT / "crates/songbird-ffi",
        )
    )
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    packages = {p["id"]: p for p in meta["packages"]}
    seen, todo = set(), [meta["resolve"]["root"]]
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        for d in nodes[i]["deps"]:
            if any(k["kind"] is None for k in d["dep_kinds"]):
                todo.append(d["pkg"])
    for i in seen:
        p = packages[i]
        if not p["source"]:
            continue  # Songbird's own crates
        folder = pathlib.Path(p["manifest_path"]).parent
        files = sorted(f for f in folder.iterdir() if f.is_file() and LICENCE_FILE.match(f.name))
        texts = [f.read_text(errors="replace").strip() for f in files]
        if not texts and p.get("license_file"):
            texts = [(folder / p["license_file"]).read_text(errors="replace").strip()]
        yield {
            "name": p["name"],
            "version": p["version"],
            "licence": (p.get("license") or "See its licence text").replace("/", " OR "),
            "texts": texts,
        }


def main():
    texts, entries = {}, []

    def keep(text):
        key = hashlib.sha256(text.encode()).hexdigest()[:16]
        texts[key] = text
        return key

    found = list(crates())
    # A crate published without its licence's text gets the licence's standard text, as its
    # SPDX expression names it (the first one of a choice), with its authors named for MIT.
    every = [t for c in found for t in c["texts"]]
    standard = {
        "Apache-2.0": next(t for t in every if t.startswith("Apache License") and "Version 2.0, January 2004" in t[:200]),
        "MIT": next(t for t in every if t.startswith("Permission is hereby granted, free of charge")),
        # No crate here ships MPL's text, so the script keeps it (scripts/licences/).
        "MPL-2.0": (ROOT / "apps/ios-native/scripts/licences/MPL-2.0.txt").read_text().strip(),
    }
    for c in found:
        if not c["texts"]:
            spdx = next((x for x in re.findall(r"[A-Za-z0-9.\-]+", c["licence"]) if x in standard), None)
            if spdx is None:
                raise SystemExit(f"{c['name']}: no text for {c['licence']}")
            text = standard[spdx]
            c["texts"] = [f"Copyright (c) the {c['name']} authors\n\n{text}" if spdx == "MIT" else text]
        entries.append({**{k: c[k] for k in ("name", "version", "licence")}, "texts": [keep(t) for t in c["texts"]]})
    entries.append({"name": "WebRTC", "version": "libwebrtc, LiveKit's build", "licence": "BSD-3-Clause, and its third-party notices", "texts": [keep(WEBRTC.read_text().strip())]})
    entries.append({"name": "Lucide icons", "version": "", "licence": "ISC, and MIT (Feather)", "texts": [keep(LUCIDE.strip())]})
    entries.sort(key=lambda e: e["name"].lower())
    missing = [e["name"] for e in entries if not e["texts"]]
    OUT.write_text(json.dumps({"components": entries, "texts": texts}, ensure_ascii=False, separators=(",", ":")) + "\n")
    print(f"{len(entries)} components, {len(texts)} distinct texts, {OUT.stat().st_size // 1024} KB")
    if missing:
        print("no licence file shipped by:", ", ".join(missing))


if __name__ == "__main__":
    main()
