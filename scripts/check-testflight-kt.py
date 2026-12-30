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
# SHA-256 of the public log key followed by the public VRF key, both decoded.
EXPECTED = "80dc2668075f0332dee8fb16623eb7f67808f94dfa24aa903a3f95f4cd9139d6"


# Public backup and plan token issuance key. Compare offline first so
# the service cannot silently substitute a different key at build time.
TOKEN = PINS.with_name("token-1.hex").read_text().strip()
TOKEN_HASH = "7a440337800356777500eb942684687ff384de272773cbf8af55f823665775b3"


# The push service's public key. Phones seal their push addresses to it, one for each private
# group. Without it a closed app is never told about a message in one, and nothing says so.
PUSH = PINS.with_name("push-public.hex").read_text().strip()


def verify_push(key):
    if not re.fullmatch(r"[a-f0-9]{64}", key) or len(set(key)) == 1:
        sys.exit("config/testflight/push-public.hex must hold the push service's public key: "
                 "the push_public_key of the deployment, 64 hex digits (docs/RUNBOOKS/delivery.md)")


def verify_token(key):
    if (not isinstance(key, str) or not re.fullmatch(r"[a-f0-9]{64}", key)
            or hashlib.sha256(bytes.fromhex(key)).hexdigest() != TOKEN_HASH):
        sys.exit("Unexpected Songbird public token key")


def read_token_keys(raw):
    try:
        data = json.loads(raw, object_pairs_hook=unique)
        if not isinstance(data, dict) or type(data.get("current")) is not int or data["current"] != 1:
            sys.exit("Unexpected active token key ID")
        entries = data.get("keys")
        if not isinstance(entries, list) or not all(
            isinstance(k, dict) and type(k.get("id")) is int for k in entries
        ):
            sys.exit("Invalid token key list")
        matches = [k.get("public") for k in entries if k["id"] == 1]
        if len(matches) != 1:
            sys.exit("Expected exactly one active token key")
        verify_token(matches[0])
    except (ValueError, RecursionError):
        sys.exit("Invalid token key JSON")


def verify(pair):
    log, vrf = pair
    if not all(isinstance(k, str) and re.fullmatch(r"[a-fA-F0-9]{64}", k) for k in pair):
        sys.exit("Expected two 32-byte public transparency keys in hex")
    if hashlib.sha256(bytes.fromhex(log + vrf)).hexdigest() != EXPECTED:
        sys.exit("Public log and VRF keys do not match the reviewed TestFlight pair")


def unique(fields):
    if len(dict(fields)) != len(fields):
        raise ValueError
    return dict(fields)


def read_pair(raw, *, manifest=False):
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
                    if data.find(TOKEN.encode()) < 0:
                        sys.exit(f"Backup token key missing from {binary}")
                    if data.find(manifest) < 0:
                        sys.exit(f"Reviewed TestFlight manifest missing from {binary}")
        except (OSError, ValueError):
            sys.exit(f"Cannot inspect {binary} in the supplied app bundle")


def check_bundle(bundle, manifest):
    """Play internal testing passes the same keys to Rust as compile-time hex."""
    pins = json.loads(manifest)
    missing = {pins[k].encode() for k in ("log", "vrf")}
    missing.add(TOKEN.encode())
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
        conn.request("GET", "/v1/tokens/keys")
        response = conn.getresponse()
        raw = response.read(4097)
        if response.status != 200 or len(raw) > 4096:
            sys.exit("Cannot read the public backup token key")
        read_token_keys(raw)
    except (OSError, http.client.HTTPException):
        sys.exit("Cannot verify the deployed transparency keys over HTTPS")
    finally:
        conn.close()
    print("Deployed transparency and backup token keys match the build")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, help="check the linked Songbird.app bundle")
    parser.add_argument("--aab", type=Path, help="check the Play internal testing bundle")
    parser.add_argument("--push-key", action="store_true",
                        help="also require the push service's key, as every release build does")
    parser.add_argument("--live", action="store_true", help="compare against the unsigned API")
    args = parser.parse_args()
    verify_token(TOKEN)
    manifest = PINS.read_bytes()
    read_pair(manifest, manifest=True)
    supplied = (os.getenv("SONGBIRD_KT_LOG_KEY"), os.getenv("SONGBIRD_KT_VRF_KEY"))
    if supplied != (None, None):
        verify(supplied)
    print("TestFlight public transparency and token pins verified")
    if args.push_key or args.app or args.aab:
        verify_push(PUSH)
        print("Push service key present")
    if args.app:
        check_app(args.app, manifest)
        print("Reviewed manifest present in Songbird and SongbirdNotify")
    if args.aab:
        check_bundle(args.aab, manifest)
        print("Reviewed public keys present in the Android arm64 core")
    if args.live:
        live()
