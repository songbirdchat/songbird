#!/usr/bin/env python3
"""Builds crates/emoji/data/cldr-words.pack: each language's emoji names and search words from
Unicode CLDR (D-0349), so emoji search works in the phone's language with nothing fetched.

Run it only to update CLDR (pin a new CLDR below and record it). Layout:

    "SBEK" | version u16 = 1 | count u16
    count x (tag_len u8 | tag (ASCII, CLDR's, like "en" or "zh_Hant") | offset u32
             | packed_len u32 | text_len u32)                 all little-endian, tags sorted
    each language's text, raw DEFLATE: one line per emoji, "emoji TAB name TAB word US word ..."
    (US = 0x1F), emoji as CLDR writes them; skin-tone forms are left out (they share their
    base's words).

CLDR data: Unicode, Inc., Unicode License v3, https://www.unicode.org/license.txt
Usage: scripts/emoji-words.py <empty work folder>
"""
import json, os, struct, sys, urllib.request, zlib, hashlib

CLDR = "49.0.0"
BASE = "https://raw.githubusercontent.com/unicode-org/cldr-json/" + CLDR + "/cldr-json/"
LANGUAGES = [
    "ar", "bg", "bn", "ca", "cs", "da", "de", "el", "en", "es", "et", "fa", "fi", "fil", "fr",
    "he", "hi", "hr", "hu", "id", "it", "ja", "ko", "lt", "lv", "ms", "nl", "no", "pl", "pt",
    "ro", "ru", "sk", "sl", "sr", "sv", "sw", "th", "tr", "uk", "ur", "vi", "zh", "zh-Hant",
]
TONES = {chr(c) for c in range(0x1F3FB, 0x1F400)}
OUT = os.path.join(os.path.dirname(__file__), "..", "crates", "emoji", "data", "cldr-words.pack")


def get(url, path):
    if not os.path.exists(path):
        req = urllib.request.Request(url, headers={"User-Agent": "songbird-build"})
        with urllib.request.urlopen(req, timeout=60) as r:
            open(path, "wb").write(r.read())
    return json.load(open(path, "rb"))


def clean(s):
    return " ".join(s.replace("\t", " ").replace("\n", " ").replace("\x1f", " ").split())


def main(work):
    os.makedirs(work, exist_ok=True)
    entries = {}
    for lang in LANGUAGES:
        words = {}
        for kind in ("annotations", "annotationsDerived"):
            d = get(f"{BASE}cldr-annotations{'-derived' if kind.endswith('Derived') else ''}-full/{kind}/{lang}/annotations.json",
                    os.path.join(work, f"{lang}-{kind}.json"))
            for emoji, a in d[kind]["annotations"].items():
                if TONES & set(emoji) or not a.get("tts"):
                    continue
                name = clean(a["tts"][0])
                kws = [clean(k) for k in a.get("default", []) if clean(k) and clean(k) != name]
                words[emoji] = (name, kws)
        text = "".join(f"{e}\t{n}\t{chr(0x1f).join(k)}\n" for e, (n, k) in sorted(words.items()))
        body = text.encode()
        c = zlib.compressobj(9, zlib.DEFLATED, -15)
        entries[lang.replace("-", "_")] = (c.compress(body) + c.flush(), len(body))
    tags = sorted(entries)
    head = b"SBEK" + struct.pack("<HH", 1, len(tags))
    offset = len(head) + sum(1 + len(t) + 12 for t in tags)
    index, blobs = b"", b""
    for t in tags:
        packed, n = entries[t]
        index += struct.pack("<B", len(t)) + t.encode() + struct.pack("<III", offset, len(packed), n)
        offset += len(packed)
        blobs += packed
    data = head + index + blobs
    open(OUT, "wb").write(data)
    print(len(tags), "languages,", len(data), "bytes, sha256", hashlib.sha256(data).hexdigest())


if __name__ == "__main__":
    main(sys.argv[1])
