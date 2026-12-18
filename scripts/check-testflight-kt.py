#!/usr/bin/env python3
"""Verify TestFlight trust anchors offline. --live also checks the deployed API."""
import argparse
import hashlib
import http.client
import json
import mmap
import os
from pathlib import Path
import re
import sys
import zipfile

HOST = "api.songbird.chat"
PINS = Path(__file__).resolve().parents[1] / "config/testflight/kt.json"
# D-0357. SHA-256 of the public log key followed by the public VRF key, both decoded.
EXPECTED = "80dc2668075f0332dee8fb16623eb7f67808f94dfa24aa903a3f95f4cd9139d6"


def verify(pair):
    log, vrf = pair
    if not all(isinstance(k, str) and re.fullmatch(r"[a-fA-F0-9]{64}", k) for k in pair):
        sys.exit("Expected two 32-byte public transparency keys in hex")
    if hashlib.sha256(bytes.fromhex(log + vrf)).hexdigest() != EXPECTED:
        sys.exit("Public log and VRF keys do not match the reviewed TestFlight pair")


def read_pair(raw, *, manifest=False):
    def unique(fields):
        if len(dict(fields)) != len(fields):
            raise ValueError
        return dict(fields)

    try:
        obj = json.loads(raw, object_pairs_hook=unique)
    except (ValueError, RecursionError):
        sys.exit("Invalid transparency key JSON")
    if not isinstance(obj, dict):
        sys.exit("Expected a transparency key object")
    if manifest and (set(obj) != {"server", "log", "vrf"} or obj.get("server") != HOST):
        sys.exit("Unexpected TestFlight server or manifest fields")
    verify((obj.get("log"), obj.get("vrf")))


def check_app(app, manifest):
    """Catch stale prebuilt cores before signing or distributing the iOS app."""
    for binary in ("Songbird", "PlugIns/SongbirdNotify.appex/SongbirdNotify"):
        try:
            with (app / binary).open("rb") as file:
                with mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as data:
                    if data.find(manifest) < 0:
                        sys.exit(f"Reviewed TestFlight manifest missing from {binary}")
        except (OSError, ValueError):
            sys.exit(f"Cannot inspect {binary} in the supplied app bundle")


def check_bundle(bundle, manifest):
    """Play internal testing passes the same keys to Rust as compile-time hex."""
    pins = json.loads(manifest)
    missing = {pins[k].encode() for k in ("log", "vrf")}
    try:
        with zipfile.ZipFile(bundle) as archive:
            with archive.open("base/lib/arm64-v8a/libsongbird_ffi.so") as core:
                tail = b""
                while block := core.read(1024 * 1024):
                    data = tail + block
                    missing = {key for key in missing if key not in data}
                    tail = data[-63:]  # A 64-character key can span two blocks.
    except (OSError, KeyError, zipfile.BadZipFile):
        sys.exit("Cannot inspect the Android arm64 core in the supplied bundle")
    if missing:
        sys.exit("Reviewed public keys missing from the Android arm64 core")


def live():
    conn = http.client.HTTPSConnection(HOST, timeout=10)
    try:
        conn.request("GET", "/v1/kt/keys")
        response = conn.getresponse()
        if response.status != 200:
            sys.exit(f"Unsigned GET /v1/kt/keys returned HTTP {response.status}")
        raw = response.read(4097)
        if len(raw) > 4096:
            sys.exit("Oversized public key response")
        read_pair(raw)
    except (OSError, http.client.HTTPException):
        sys.exit("Cannot verify the deployed transparency keys over HTTPS")
    finally:
        conn.close()
    print("Deployed transparency keys match TestFlight")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, help="check the linked Songbird.app bundle")
    parser.add_argument("--aab", type=Path, help="check the Play internal testing bundle")
    parser.add_argument("--live", action="store_true", help="compare against the unsigned API")
    args = parser.parse_args()
    manifest = PINS.read_bytes()
    read_pair(manifest, manifest=True)
    supplied = (os.getenv("SONGBIRD_KT_LOG_KEY"), os.getenv("SONGBIRD_KT_VRF_KEY"))
    if supplied != (None, None):
        verify(supplied)
    print("TestFlight public transparency pins verified")
    if args.app:
        check_app(args.app, manifest)
        print("Reviewed manifest present in Songbird and SongbirdNotify")
    if args.aab:
        check_bundle(args.aab, manifest)
        print("Reviewed public keys present in the Android arm64 core")
    if args.live:
        live()
