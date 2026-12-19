"""Run from bench/http-codecs. Only the HTTP phase opens sockets, on loopback."""
import csv
import json
from pathlib import Path
import statistics
import subprocess
import sys

TARGET = Path("target")
BIN = TARGET / "release/songbird-bench-http-codecs"
MICRO = 4
HTTP = 12


def capture(args, path):
    with path.open("w") as out:
        subprocess.run(args, stdout=out, check=True)


def collect():
    results = {}
    with (TARGET / "alloc.log").open() as f:
        for row in csv.reader(f):
            # With --nocapture the test runner may prefix the first line with its test name.
            if row and row[0].split() and row[0].split()[-1] == "alloc":
                _, case, codec, size, *alloc = row
                assert len(alloc) == 4
                results[case, codec] = [int(size), *map(int, alloc)]
    assert len(results) == 42
    samples = {key: [[], [], [], []] for key in results}
    with (TARGET / "rounds.csv").open("w") as f:
        out = csv.writer(f, lineterminator="\n")
        out.writerow(["case", "codec", "round", "encode_ns", "decode_ns",
                      "http_p50_ns", "http_p99_ns"])
        for i in range(HTTP):
            seen = set()
            with (TARGET / f"http-{i}.csv").open() as rows:
                for run, case, codec, size, p50, p99 in csv.reader(rows):
                    key = case, codec
                    assert key not in seen and int(run) == i and int(size) == results[key][0]
                    seen.add(key)
                    values = []
                    for j, op in enumerate(("encode", "decode")):
                        if i >= MICRO:
                            values.append("")
                            continue
                        estimates = (TARGET / f"codec-{i}" / f"{case}-{codec}-{op}"
                                     / "new/estimates.json")
                        ns = json.loads(estimates.read_text())["median"]["point_estimate"]
                        samples[key][j].append(ns)
                        values.append(round(ns, 2))
                    samples[key][2].append(int(p50))
                    samples[key][3].append(int(p99))
                    out.writerow([*key, i, *values, p50, p99])
            assert seen == results.keys()
    with (TARGET / "summary.csv").open("w") as f:
        out = csv.writer(f, lineterminator="\n")
        out.writerow(["case", "codec", "body_bytes", "encode_allocs", "encode_requested_bytes",
                      "decode_allocs", "decode_requested_bytes", "encode_ns", "decode_ns",
                      "http_p50_ns", "http_p99_ns"])
        for key, fields in results.items():
            out.writerow([*key, *fields, *(round(statistics.median(v), 2) for v in samples[key])])
    print("Results in target/summary.csv and target/rounds.csv")


def main():
    if sys.argv[1:] == ["--summarize"]:
        collect()
        return
    if sys.argv[1:]:
        raise SystemExit("usage: python3 run.py [--summarize]")
    subprocess.run(["cargo", "build", "--release", "--locked"], check=True)
    capture(["cargo", "test", "--release", "--locked", "--", "--nocapture",
             "--test-threads=1"], TARGET / "alloc.log")
    for i in range(HTTP):
        print(f"HTTP round {i + 1}/{HTTP}", flush=True)
        capture([BIN, "http", str(i)], TARGET / f"http-{i}.csv")
        if i < MICRO:
            print(f"Criterion round {i + 1}/{MICRO}", flush=True)
            with (TARGET / f"micro-{i}.log").open("w") as log:
                subprocess.run([BIN, "micro", str(i)], check=True,
                               stdout=log, stderr=subprocess.STDOUT)
    collect()


if __name__ == "__main__":
    main()
