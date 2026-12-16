#!/usr/bin/env python3
"""Builds crates/emoji/data/noto-animated.pack from Google's Animated Noto Emoji (D-0337).

Run it only to update the set; the app never fetches an emoji (no server learns which emoji
someone received). It downloads the index and every animation once, checks each parses, keeps
the JSON as Google made it, minified, and writes one file the core reads:

    "SBEM" | version u16 = 1 | count u16
    count x (key_len u8 | key (ASCII hex code points joined by "_", without U+FE0F)
             | offset u32 | packed_len u32 | json_len u32)       all little-endian, keys sorted
    the animations, each raw DEFLATE

Animated Noto Emoji: (c) Google, CC BY 4.0, https://googlefonts.github.io/noto-emoji-animation/
Usage: scripts/emoji-motion.py <empty work folder>
"""
import json, os, struct, sys, urllib.request, zlib, hashlib

INDEX = "https://googlefonts.github.io/noto-emoji-animation/data/api.json"
ART = "https://fonts.gstatic.com/s/e/notoemoji/latest/{}/lottie.json"
OUT = os.path.join(os.path.dirname(__file__), "..", "crates", "emoji", "data", "noto-animated.pack")
MOST_JSON = 2 * 1024 * 1024


def get(url):
    req = urllib.request.Request(url, headers={"User-Agent": "songbird-build"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read()


def key(codepoint):
    return "_".join(p for p in codepoint.lower().split("_") if p != "fe0f")


def main(work):
    os.makedirs(work, exist_ok=True)
    icons = json.loads(get(INDEX))["icons"]
    entries = {}
    for icon in icons:
        cp = icon["codepoint"]
        path = os.path.join(work, cp + ".json")
        if not os.path.exists(path):
            try:
                open(path, "wb").write(get(ART.format(cp)))
            except Exception as e:  # Google serves no animation for a few (flags, (c), (R)).
                print("skipped", cp, e, file=sys.stderr)
                continue
        anim = json.load(open(path, "rb"))
        body = json.dumps(anim, separators=(",", ":"), ensure_ascii=False).encode()
        assert len(body) <= MOST_JSON, cp
        c = zlib.compressobj(9, zlib.DEFLATED, -15)
        entries[key(cp)] = (c.compress(body) + c.flush(), len(body))
    keys = sorted(entries)
    head = b"SBEM" + struct.pack("<HH", 1, len(keys))
    index_len = sum(1 + len(k) + 12 for k in keys)
    offset, index, blobs = len(head) + index_len, b"", b""
    for k in keys:
        packed, n = entries[k]
        index += struct.pack("<B", len(k)) + k.encode() + struct.pack("<III", offset, len(packed), n)
        offset += len(packed)
        blobs += packed
    data = head + index + blobs
    open(OUT, "wb").write(data)
    print(len(keys), "animations,", len(data), "bytes, sha256", hashlib.sha256(data).hexdigest())


if __name__ == "__main__":
    main(sys.argv[1])
