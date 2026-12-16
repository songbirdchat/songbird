#!/usr/bin/env python3
"""Writes the open-source licences the Android app ships (PL-12) to `app/src/main/assets/licences.json`.

The same file the iOS app ships (D-0234, `apps/ios-native/scripts/gen-licences.py`), for what the
Android app links:

- every third-party crate the core (crates/songbird-ffi) builds for Android (aarch64-linux-android),
  from `cargo metadata` (normal dependencies only), with the LICENSE, COPYING and NOTICE files from
  each crate's source;
- libwebrtc (calls), with the LICENSE.md LiveKit's Android build carries;
- Lucide's icons (NSH's icons, drawn as vector drawables), with its ISC notice and Feather's MIT;
- Google's Animated Noto Emoji (CC BY 4.0, D-0332), repackaged unchanged in the core;
- every Maven artifact in the app's release runtime classpath (Compose and AndroidX, CameraX,
  ZXing, the UnifiedPush connector, Play Billing and the Play services pieces it brings,
  kotlinx-coroutines, Kotlin's standard library…), resolved by Gradle, with the licence its POM
  names (or its parent POM's), the licence files inside the artifact, and the third-party notices
  an AAR carries (`third_party_licenses.json`).

Identical texts are kept once. Run from the repository root with Gradle's Java on the PATH (as
for building the app), after the core's or the app's dependencies change, and commit the result:

    python3 apps/android-native/scripts/gen-licences.py
"""
import hashlib
import json
import os
import pathlib
import re
import subprocess
import xml.etree.ElementTree as ET
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[3]
APP = ROOT / "apps/android-native"
OUT = APP / "app/src/main/assets/licences.json"
GRADLE_CACHE = pathlib.Path(os.environ.get("GRADLE_USER_HOME", pathlib.Path.home() / ".gradle")) / "caches/modules-2/files-2.1"
MPL = ROOT / "apps/ios-native/scripts/licences/MPL-2.0.txt"


def target_dir():
    """The cargo target folder: this checkout's, or the one `target/boltffi` points into."""
    t = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    if (t / "libwebrtc").exists():
        return t
    return (t / "boltffi").resolve().parent


WEBRTC = target_dir() / "libwebrtc/android-arm64-release/LICENSE.md"

NOTO = """Animated Noto Emoji © Google, CC BY 4.0: https://creativecommons.org/licenses/by/4.0/

Songbird plays these animations when a message is a single emoji. The files are Google's, from fonts.gstatic.com, repackaged unchanged (minified and compressed) inside Songbird's core; nothing is fetched while Songbird runs."""

LUCIDE_PATH = ROOT / "apps/ios-native/scripts/gen-licences.py"
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense)", re.I)
NS = {"m": "http://maven.apache.org/POM/4.0.0"}


def lucide():
    """Lucide's notice, exactly as the iOS generator keeps it."""
    src = LUCIDE_PATH.read_text()
    return re.search(r'LUCIDE = """(.*?)"""', src, re.S).group(1).strip()


def crates():
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--filter-platform", "aarch64-linux-android"],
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


# MARK: - Maven

def runtime_artifacts():
    """group:artifact:version of every module in the release runtime classpath, as Gradle resolves it."""
    out = subprocess.check_output(
        ["gradle", "-q", ":app:dependencies", "--configuration", "releaseRuntimeClasspath"],
        cwd=APP,
        text=True,
    )
    found = set()
    for m in re.finditer(r"--- ([A-Za-z0-9_.\-]+):([A-Za-z0-9_.\-]+):([^\s]+)(?: -> ([^\s]+))?", out):
        group, artifact, version, chosen = m.groups()
        found.add((group, artifact, chosen or version))
    return sorted(found)


def cached(group, artifact, version, ext):
    folder = GRADLE_CACHE / group / artifact / version
    if not folder.exists():
        return None
    return next(iter(sorted(folder.glob(f"*/{artifact}-{version}.{ext}"))), None)


def shipped(group, artifact, version):
    """The module's AAR or jar (Kotlin Multiplatform variants name it after the variant: `ui.aar`)."""
    folder = GRADLE_CACHE / group / artifact / version
    if not folder.exists():
        return None
    found = [f for f in sorted(folder.glob("*/*")) if f.suffix in (".aar", ".jar") and not re.search(r"-(sources|javadoc)\.jar$", f.name)]
    return next(iter(sorted(found, key=lambda f: f.suffix != ".aar")), None)


def pom_licences(group, artifact, version, depth=0):
    """The licences a POM names, following its parents."""
    pom = cached(group, artifact, version, "pom")
    if pom is None or depth > 6:
        return [], ""
    root = ET.parse(pom).getroot()
    q = lambda e, path: e.find(path, NS) if root.tag.startswith("{") else e.find(path.replace("m:", ""))
    qa = lambda e, path: e.findall(path, NS) if root.tag.startswith("{") else e.findall(path.replace("m:", ""))
    names = []
    for lic in qa(root, "m:licenses/m:license"):
        name = (q(lic, "m:name").text or "").strip() if q(lic, "m:name") is not None else ""
        url = (q(lic, "m:url").text or "").strip() if q(lic, "m:url") is not None else ""
        names.append((name, url))
    title = q(root, "m:name")
    title = (title.text or "").strip() if title is not None else ""
    if names:
        return names, title
    parent = q(root, "m:parent")
    if parent is not None:
        g = q(parent, "m:groupId").text.strip()
        a = q(parent, "m:artifactId").text.strip()
        v = q(parent, "m:version").text.strip()
        return pom_licences(g, a, v, depth + 1)[0], title
    return [], title


def spdx(name, url):
    n, u = name.lower(), url.lower()
    if "apache" in n or "apache.org/licenses/license-2.0" in u:
        return "Apache-2.0"
    if "android software development kit" in n:
        return "Android Software Development Kit License"
    if re.search(r"\bmit\b", n) or "opensource.org/licenses/mit" in u:
        return "MIT"
    if "bsd" in n and ("3" in n or "new" in n or "revised" in n) or "bsd-3-clause" in u:
        return "BSD-3-Clause"
    if "bsd" in n:
        return "BSD-3-Clause" if "protobuf" in u else name
    return name or "See its licence text"


def inside(path):
    """Licence files inside a jar or an AAR (and the AAR's classes.jar), and an AAR's notices."""
    texts = []
    with zipfile.ZipFile(path) as z:
        jars = []
        for n in z.namelist():
            base = n.rsplit("/", 1)[-1]
            if n.endswith("classes.jar"):
                jars.append(n)
            elif LICENCE_FILE.match(base) and (n.count("/") == 0 or n.startswith("META-INF/")) and not n.endswith(".class"):
                texts.append(z.read(n).decode("utf-8", "replace").strip())
        if "third_party_licenses.json" in z.namelist() and "third_party_licenses.txt" in z.namelist():
            index = json.loads(z.read("third_party_licenses.json"))
            body = z.read("third_party_licenses.txt")
            # Libraries under the same text share one entry, named together.
            same = {}
            for lib, at in sorted(index.items()):
                chunk = body[at["start"]:at["start"] + at["length"]].decode("utf-8", "replace").strip()
                if chunk:
                    same.setdefault(chunk, []).append(lib)
            for chunk, libs in same.items():
                texts.append(", ".join(libs) + "\n\n" + chunk)
        for j in jars:
            with z.open(j) as f, zipfile.ZipFile(f) as inner:
                for n in inner.namelist():
                    base = n.rsplit("/", 1)[-1]
                    if LICENCE_FILE.match(base) and (n.count("/") == 0 or n.startswith("META-INF/")) and not n.endswith(".class"):
                        texts.append(inner.read(n).decode("utf-8", "replace").strip())
    return [t for t in texts if t]


def maven():
    for group, artifact, version in runtime_artifacts():
        binary = shipped(group, artifact, version)
        if binary is None:
            continue  # a BOM or a POM-only module: nothing of it ships
        names, _ = pom_licences(group, artifact, version)
        kinds = [spdx(n, u) for n, u in names] or ["See its licence text"]
        urls = [u for _, u in names if u]
        texts = inside(binary)
        yield {
            "name": f"{group}:{artifact}",
            "version": version,
            "licence": " AND ".join(dict.fromkeys(kinds)),
            "texts": texts,
            "urls": urls,
        }


def main():
    texts, entries = {}, []

    def keep(text):
        key = hashlib.sha256(text.encode()).hexdigest()[:16]
        texts[key] = text
        return key

    rust = list(crates())
    every = [t for c in rust for t in c["texts"]]
    standard = {
        "Apache-2.0": next(t for t in every if t.startswith("Apache License") and "Version 2.0, January 2004" in t[:200]),
        "MIT": next(t for t in every if t.startswith("Permission is hereby granted, free of charge")),
        "MPL-2.0": MPL.read_text().strip(),
    }
    bsd3 = next((t for t in every if "Redistribution and use in source and binary forms" in t and "Neither the name" in t), None)

    for c in rust:
        if not c["texts"]:
            kind = next((x for x in re.findall(r"[A-Za-z0-9.\-]+", c["licence"]) if x in standard), None)
            if kind is None:
                raise SystemExit(f"{c['name']}: no text for {c['licence']}")
            text = standard[kind]
            c["texts"] = [f"Copyright (c) the {c['name']} authors\n\n{text}" if kind == "MIT" else text]
        entries.append({**{k: c[k] for k in ("name", "version", "licence")}, "texts": [keep(t) for t in c["texts"]]})

    for c in maven():
        own = c["texts"]
        # The licence the POM names comes first, so each component reads its own licence before
        # any third-party notices its AAR carries.
        first = []
        for kind in c["licence"].split(" AND "):
            if kind == "Apache-2.0" and not any(t.startswith("Apache License") or "Version 2.0, January 2004" in t[:400] for t in own):
                first.append(standard["Apache-2.0"])
            elif kind == "MIT" and not any("Permission is hereby granted" in t for t in own):
                first.append(f"Copyright (c) the {c['name']} authors\n\n{standard['MIT']}")
            elif kind == "BSD-3-Clause" and not own and bsd3:
                first.append(bsd3)
            elif kind == "Android Software Development Kit License":
                url = next(iter(c["urls"]), "https://developer.android.com/studio/terms.html")
                first.append(f"{c['name']} is distributed by Google under the Android Software Development Kit License: {url}")
        all_texts = first + own
        if not all_texts:
            raise SystemExit(f"{c['name']}: no licence text for {c['licence']}")
        entries.append({"name": c["name"], "version": c["version"], "licence": c["licence"], "texts": list(dict.fromkeys(keep(t) for t in all_texts))})

    entries.append({"name": "WebRTC", "version": "libwebrtc, LiveKit's build", "licence": "BSD-3-Clause, and its third-party notices", "texts": [keep(WEBRTC.read_text().strip())]})
    entries.append({"name": "Lucide icons", "version": "", "licence": "ISC, and MIT (Feather)", "texts": [keep(lucide())]})
    # Animated single emoji (D-0332): Google's files, inside the core, repackaged unchanged.
    entries.append({"name": "Animated Noto Emoji", "version": "", "licence": "CC BY 4.0", "texts": [keep(NOTO)]})
    entries.sort(key=lambda e: e["name"].lower())
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps({"components": entries, "texts": texts}, ensure_ascii=False, separators=(",", ":")) + "\n")
    print(f"{len(entries)} components, {len(texts)} distinct texts, {OUT.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
