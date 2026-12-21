"""Compare complete Mac and iPhone add-only trials, excluding elapsed time."""
import csv
from itertools import product
import sys


def load(path):
    with open(path, newline="") as stream:
        rows = list(csv.DictReader(stream))
    cases = list(product((8, 128, 1024), ("bulk", "waves"), ("owner", "half", "ready")))
    if len(rows) != len(cases):
        raise ValueError(f"{path} expected 18 cases, got {len(rows)}")
    for row, key in zip(rows, cases):
        size, setup, mode = key
        updates = min(4, size // 4)
        adds = (1 if setup == "bulk" else max(2, size // 64)) + updates
        helpers = {"owner": 0, "half": adds // 2, "ready": adds - 1}[mode]
        if (
            (int(row["size"]), row["setup"], row["mode"]) != key
            or int(row["steps"]) != adds + updates + 2
            or int(row["adds"]) != adds
            or int(row["helped"]) != helpers
            or int(row.pop("select_us")) < 0
            or min(int(row[k]) for k in (
                "fresh_bytes", "final_bytes", "add_commit_bytes", "modeled_bytes"
            )) <= 0
        ):
            raise ValueError(f"invalid trial in {path} at {key}")
    return rows


if __name__ == "__main__":
    mac, phone = sys.argv[1:]
    if load(mac) != load(phone):
        raise ValueError("Mac and iPhone sizes or event counts differ")
    print("All 18 matched cases agree on counts and bytes.")
