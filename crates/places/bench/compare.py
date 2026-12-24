#!/usr/bin/env python3
"""Compare two local Photon servers populated by fixture.py. JSON to stdout.

python3 crates/places/bench/compare.py --requests 400 --workers 4
python3 crates/places/bench/compare.py --rust-port 24322 --requests 0 --strict
"""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from http.client import HTTPConnection, HTTPException
import json
import math
from threading import Barrier
from time import perf_counter_ns
from urllib.parse import urlencode


@dataclass(frozen=True)
class Case:
    name: str
    path: str
    language: str
    expected: int


def case(name, route="/api", accept="en-GB,en;q=0.9", status=200, **params):
    return Case(name, route + "?" + urlencode(params, doseq=True), accept, status)


# Fixture IDs are unique. No postal addresses are generated, so the address probes
# cover fallback and empty results only. Invalid inputs never enter the timing mix.
CASES = [
    case("prefix-short", q="Bu"),
    case("prefix", q="Bucur", limit=10),
    case("accent", q="București", lang="default"),
    case("ascii", q="Bucuresti"),
    case("upper", q="IAȘI", lang="en"),
    case("alias", q="Bucharest", lang="en"),
    case("german", q="Munich", lang="de"),
    case("accept-language", q="Köln", accept="de-DE,de;q=0.9,en;q=0.2"),
    case("english", q="Wien", lang="en"),
    case("french", q="Paris", lang="fr"),
    case("hyphen", q="Cluj-Napoca"),
    case("tokens", q="Cluj Napoca"),
    case("typo", q="Buchrest"),
    case("transposition", q="Lnodon"),
    case("trailing-slash", "/api/", q="Praha"),
    case("empty-result", q="NoSuchTown9876"),
    case("number", q="Cafe Test 123", limit=10),
    case("reordered", q="123 Cafe Test"),
    case("broad", q="Cafe", limit=10),
    case("bias", q="Cafe Test", lat=46.02, lon=24.001, zoom=15, limit=5),
    case("bbox", q="Cafe", bbox="24.011,46.01,24.015,46.014", limit=5),
    case("country", q="Brasov", countrycode="RO"),
    case("country-miss", q="Paris", countrycode="DE"),
    case("layers", q="London", layer=["city", "street"]),
    case("tag", q="Cafe", osm_tag="amenity:cafe", limit=3),
    case("exclude", q="Cafe", exclude="osm.amenity.cafe"),
    case("category", include="osm.amenity.cafe", lat=46.02, lon=24.001, limit=5),
    case("structured-city", "/structured", city="London"),
    case("structured-country", "/structured/", city="Paris", countrycode="FR"),
    case("address", "/structured", city="London", street="Test Road", housenumber=12),
    case("postal", "/structured", city="Bucuresti", postcode="010001"),
    case("reverse", "/reverse", lat=46.02, lon=24.001),
    case("reverse-city", "/reverse/", lat=44.4268, lon=26.1025, lang="en"),
    case("reverse-near", "/reverse", lat=46.0201, lon=24.0012, radius=1, limit=5),
    case("reverse-tag", "/reverse", lat=46.0201, lon=24.0012, osm_tag="amenity:cafe", limit=3),
    case("reverse-far", "/reverse", lat=1, lon=2, radius=1),
    case("missing-query", status=400),
    case("bad-limit", q="Paris", limit="bad", status=400),
    case("missing-lon", "/reverse", lat=44, status=400),
    case("missing-address", "/structured", lang="en", status=400),
]
HEADERS = ("Content-Type", "Content-Language", "Cache-Control", "Vary", "Access-Control-Allow-Origin")
BODY_LIMIT = 1024 * 1024


def request(conn, sample):
    # Direct connection, fixed loopback IP, no redirect following or environment proxies.
    try:
        conn.request("GET", sample.path, headers={"Accept": "application/json", "Accept-Language": sample.language})
        response = conn.getresponse()
        data = response.read(BODY_LIMIT + 1)
        if len(data) > BODY_LIMIT or not response.isclosed():
            conn.close()
            return "invalid_size", {}, b""
        headers = {h: response.getheader(h) for h in HEADERS}
        return response.status, headers, data
    except (HTTPException, OSError) as exc:
        conn.close()
        return type(exc).__name__, {}, b""


def decode(status, data):
    obj = json.loads(data)
    if not isinstance(obj, dict):
        raise ValueError
    if status != 200:
        return obj, []
    if obj["type"] != "FeatureCollection" or not isinstance(obj["features"], list):
        raise ValueError
    keys = []
    for feature in obj["features"]:
        props = feature["properties"]
        keys.append((props["osm_type"], int(props["osm_id"])))
    return obj, keys


def compare(ports):
    conns = [HTTPConnection("127.0.0.1", port, timeout=5) for port in ports]
    statuses = [Counter(), Counter()]
    counts = Counter(status_mismatch=0, unexpected_status=0, invalid_json_or_schema=0,
                     json_mismatch=0, comparable=0, order_match=0, nonempty_union=0,
                     top1_match=0, overlap_hits=0, union_hits=0)
    changes = {}
    differences = {}
    try:
        for sample in CASES:
            replies = [request(c, sample) for c in conns]
            codes = [r[0] for r in replies]
            for counter, code in zip(statuses, codes):
                counter[str(code)] += 1
            issues = {}
            if codes[0] != codes[1]:
                counts["status_mismatch"] += 1
            if codes != [sample.expected] * 2:
                counts["unexpected_status"] += 1
                issues["status"] = codes
            for header in HEADERS:
                a, b = [h.get(header) for _, h, _ in replies]
                if a != b:
                    counts["header_mismatch_" + header] += 1
                    changes.setdefault(header, []).append(sample.name)
            try:
                (left, ref), (right, got) = [decode(code, data) for code, _, data in replies]
            except (KeyError, ValueError, TypeError, RecursionError, OverflowError):
                counts["invalid_json_or_schema"] += 1
                issues["invalid_json_or_schema"] = True
            else:
                if left != right:
                    counts["json_mismatch"] += 1
                    issues["json"] = "different"
                if codes == [200, 200]:
                    counts["comparable"] += 1
                    if ref == got:
                        counts["order_match"] += 1
                    else:
                        issues["order"] = [ref, got]
                    if ref or got:
                        counts["nonempty_union"] += 1
                        counts["top1_match"] += ref[:1] == got[:1]
                        counts["overlap_hits"] += sum((Counter(ref) & Counter(got)).values())
                        counts["union_hits"] += sum((Counter(ref) | Counter(got)).values())
            if issues:
                differences[sample.name] = issues
    finally:
        for conn in conns:
            conn.close()
    return {
        "cases": len(CASES), "statuses": dict(zip(("java", "rust"), statuses)),
        "counts": counts, "header_differences": changes, "differences": differences,
        "top1_fraction": counts["top1_match"] / counts["nonempty_union"] if counts["nonempty_union"] else None,
        "overlap_jaccard": counts["overlap_hits"] / counts["union_hits"] if counts["union_hits"] else None,
    }


def timing(port, total, workers, warmup):
    mix = [c for c in CASES if c.expected == 200]
    # One persistent connection per worker. Synchronize after all warmup requests.
    start = []
    gate = Barrier(workers, action=lambda: start.append(perf_counter_ns()))

    def worker(index):
        conn = HTTPConnection("127.0.0.1", port, timeout=5)
        times = []
        codes = Counter()
        try:
            for i in range(warmup):
                request(conn, mix[(i * workers + index) % len(mix)])
            gate.wait()
            for i in range(index, total, workers):
                sample = mix[i % len(mix)]
                before = perf_counter_ns()
                status, _, _ = request(conn, sample)
                after = perf_counter_ns()
                codes[str(status)] += 1
                if status == 200:
                    times.append(after - before)
            return times, codes, after
        finally:
            conn.close()

    with ThreadPoolExecutor(max_workers=workers) as pool:
        results = list(pool.map(worker, range(workers)))
    elapsed = (max(end for _, _, end in results) - start[0]) / 1e9
    samples = sorted(t for times, _, _ in results for t in times)
    codes = sum((counts for _, counts, _ in results), Counter())
    return {
        "attempts": total, "workers": workers, "warmup_per_worker": warmup,
        "statuses": codes, "errors": total - len(samples),
        "seconds": round(elapsed, 4), "requests_per_second": round(total / elapsed, 2),
        "ok_per_second": round(len(samples) / elapsed, 2),
        "http_200_ms": {
            f"p{p}": round(samples[math.ceil(p * len(samples) / 100) - 1] / 1e6, 3) if samples else None
            for p in (50, 95, 99)
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--java-port", type=int, default=24322)
    parser.add_argument("--rust-port", type=int, default=24323)
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--requests", type=int, default=360, help="timed requests per server, 0 to skip")
    parser.add_argument("--warmup", type=int, default=4, help="untimed requests per worker")
    parser.add_argument("--strict", action="store_true", help="fail also on any body or header difference")
    args = parser.parse_args()
    ports = (args.java_port, args.rust_port)
    if not all(1024 <= p <= 65535 for p in ports):
        parser.error("loopback ports must be in 1024..65535")
    if not 1 <= args.workers <= 64 or not 0 <= args.warmup <= 1000 or not 0 <= args.requests <= 1_000_000:
        parser.error("workers 1..64, warmup 0..1000, requests 0..1000000")
    if 0 < args.requests < args.workers:
        parser.error("requests must be zero or at least workers")
    report = compare(ports)
    counts = report["counts"]
    failed = bool(counts["unexpected_status"] or counts["invalid_json_or_schema"])
    if args.requests and not counts["invalid_json_or_schema"]:
        # Run separately so neither server competes with the other for CPU.
        report["timing"] = {
            label: timing(port, args.requests, args.workers, args.warmup)
            for label, port in zip(("java", "rust"), ports)
        }
        failed |= any(run["errors"] for run in report["timing"].values())
    print(json.dumps(report, indent=2))
    mismatch = bool(report["differences"] or report["header_differences"])
    return int(failed or (args.strict and mismatch))


if __name__ == "__main__":
    raise SystemExit(main())
