"""Audit the payload totals for a tree-bearing private Welcome."""
import csv
from pathlib import Path
import sys


def main(path):
    results = {}
    with Path(path).open(newline="") as stream:
        for record in csv.DictReader(stream):
            r = {k: int(v) for k, v in record.items()}
            key = r["size"], r["helper"]
            direct = sum(r[k] for k in ("commit", "request", "envelope", "attachment"))
            if (key in results or direct != r["direct"]
                    or r["returned"] != direct + r["helper"] * r["welcome"]
                    or not 0 < r["envelope"] <= 65536
                    or (r["request"] > 0) != bool(r["helper"])):
                raise ValueError(f"invalid trial at {key}")
            results[key] = r
    sizes = [*range(3, 129), 1024]
    if set(results) != {(n, h) for n in sizes for h in (0, 1)}:
        raise ValueError("unexpected coverage")
    for route in ("direct", "returned"):
        savings = {n: 100*(1-results[n, 1][route]/results[n, 0][route]) for n in sizes}
        print(route, "saves bytes at", sum(x > 0 for x in savings.values()), "sizes")
        print("No saving through 128 at", [n for n in sizes[:-1] if savings[n] <= 0])
        for n in (3, 4, 5, 6, 7, 8, 9, 10, 16, 17, 18, 32, 64, 128, 1024):
            print(n, results[n, 0][route], results[n, 1][route], round(savings[n], 2))


if __name__ == "__main__":
    main(sys.argv[1])
