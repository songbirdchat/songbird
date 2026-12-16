#!/usr/bin/env python3
"""Writes the open-source licences the desktop app ships (PL-12, D-0234) to
`apps/desktop/src/you/licences.txt`.

Everything the app links on any of its platforms, each with its licence and the full texts its
authors ship:

- every third-party crate `apps/desktop` builds, from `cargo metadata` (normal dependencies
  only; build tools and tests don't ship), with the LICENSE, COPYING and NOTICE files from each
  crate's source;
- libwebrtc (calls), with the LICENSE.md LiveKit's build carries (its third-party notices too);
- Lucide's icons, with its ISC notice and the Feather MIT notice it carries;
- Google's Animated Noto Emoji (D-0337), CC BY 4.0, with the licence's link.

Identical texts are kept once. The file is plain text the app reads without a parser of its
own: one component a line (name, version, licence, text keys; tab separated), a line holding
only U+001E, then each text after a line of U+001D and its key.

Run from the repository root after the app's dependencies change, and commit the result:

    python3 apps/desktop/scripts/gen-licences.py
"""
import hashlib
import importlib.util
import json
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[3]
APP = ROOT / "apps/desktop"
OUT = APP / "src/you/licences.txt"
IOS = ROOT / "apps/ios-native"

NOTO = """Animated Noto Emoji © Google, CC BY 4.0.

Songbird plays these animations when a message is a single emoji. They are Google's Lottie
files, repackaged unchanged (minified and compressed) inside the app; nothing is fetched.

Licence: Creative Commons Attribution 4.0 International
https://creativecommons.org/licenses/by/4.0/
Source: https://googlefonts.github.io/noto-emoji-animation/"""

LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense)", re.I)


def ios_generator():
    """The iOS generator, for the notices both apps carry word for word (Lucide's)."""
    spec = importlib.util.spec_from_file_location("ios_licences", IOS / "scripts/gen-licences.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def webrtc_text():
    """libwebrtc's notice: from the build fetched for this computer, else the one the iOS app
    ships (the same LiveKit build)."""
    for found in sorted((ROOT / "target/libwebrtc").glob("*/LICENSE.md")):
        return found.read_text(errors="replace").strip()
    shipped = json.loads((IOS / "Songbird/Support/licences.json").read_text())
    entry = next(c for c in shipped["components"] if c["name"] == "WebRTC")
    return shipped["texts"][entry["texts"][0]]


def crates():
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked", "--offline"], cwd=APP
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
        # A file holding only the licence's name ("MIT OR Apache-2.0") is no text: the
        # standard one stands in for it below.
        texts = [t for t in texts if len(t) > 100]
        if not texts and p.get("license_file"):
            texts = [(folder / p["license_file"]).read_text(errors="replace").strip()]
        yield {
            "name": p["name"],
            "version": p["version"],
            "licence": (p.get("license") or "See its licence text").replace("/", " OR "),
            "texts": texts,
        }


def clean(text):
    """A text without the two characters the file is cut at, and without tabs gone astray."""
    return text.replace("\x1d", "").replace("\x1e", "").replace("\r\n", "\n")


def main():
    texts, entries = {}, []

    def keep(text):
        text = clean(text)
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
        "MPL-2.0": (IOS / "scripts/licences/MPL-2.0.txt").read_text().strip(),
    }
    for c in found:
        if not c["texts"]:
            spdx = next((x for x in re.findall(r"[A-Za-z0-9.\-]+", c["licence"]) if x in standard), None)
            if spdx is None:
                raise SystemExit(f"{c['name']}: no text for {c['licence']}")
            text = standard[spdx]
            c["texts"] = [f"Copyright (c) the {c['name']} authors\n\n{text}" if spdx == "MIT" else text]
        entries.append((c["name"], c["version"], c["licence"], [keep(t) for t in c["texts"]]))
    entries.append(("WebRTC", "libwebrtc, LiveKit's build", "BSD-3-Clause, and its third-party notices", [keep(webrtc_text())]))
    entries.append(("Lucide icons", "", "ISC, and MIT (Feather)", [keep(ios_generator().LUCIDE.strip())]))
    # The animated single emoji (D-0337), inside songbird-emoji.
    entries.append(("Animated Noto Emoji", "Google", "CC BY 4.0, repackaged unchanged", [keep(NOTO)]))
    entries.sort(key=lambda e: (e[0].lower(), e[1]))

    lines = ["\t".join([name, version, licence.replace("\t", " "), ",".join(keys)]) for name, version, licence, keys in entries]
    body = "\n".join(lines) + "\n\x1e\n" + "".join(f"\x1d{key}\n{text}\n" for key, text in sorted(texts.items()))
    OUT.write_text(body)
    print(f"{len(entries)} components, {len(texts)} distinct texts, {OUT.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
