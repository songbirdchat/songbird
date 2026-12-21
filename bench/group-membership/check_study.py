"""Reconcile both clients and compare with the exhaustive local sweep."""
import csv
from itertools import product
from pathlib import Path
from statistics import median
import sys

OWNERS = ("phone", "sim")
SIZES = (8, 9, 10, 11, 12, 16, 17, 18, 24, 32, 33, 34, 48, 64, 65, 66, 96, 128)
CASES = ("decline", "ready")
FAULTS = ("staged", "partial", "lost_ack", "owner_add", "helper_add", "remove")


def require(ok, label):
    if not ok:
        raise ValueError(f"invalid or inconsistent result at {label}")


def load(root, name, columns, matrix):
    rows = {}
    with (root / f"{name}.csv").open(newline="") as stream:
        for record in csv.DictReader(stream):
            row = {k: v if k in ("owner", "case") else int(v) for k, v in record.items()}
            key = tuple(row.pop(c) for c in columns.split())
            require(key not in rows and row["elapsed_us"] > 0, (name, key))
            rows[key] = row
    require(set(rows) == set(product(*matrix)), name)
    return rows


def metrics(row, case):
    require(row["delegated"] == int(case == "ready")
            and 0 < row["add_bytes"] < row["exchange_bytes"] < row["sent"] + row["received"]
            and row["update_bytes"] > 0, row)
    return tuple(row[k] for k in ("add_bytes", "update_bytes", "exchange_bytes"))


def main(root):
    sweep = load(root, "sweep", "size owner case",
                 (range(8, 129), OWNERS, (*CASES, "restricted")))
    rounds = range(1, 6)
    phone, sim = [load(root, f"cutoff-{side}", "round size owner case",
                       (rounds, SIZES, OWNERS, CASES)) for side in OWNERS]
    for key, p in phone.items():
        s = sim[key]
        require(metrics(s, key[-1]) == metrics(p, key[-1]) == metrics(sweep[key[1:]], key[-1])
                and (s["received"], s["sent"]) == (p["sent"], p["received"]), key)

    print("size local delegated saved% phone_ms(local,delegated) sim_ms(local,delegated)")
    winners = []
    for n in range(8, 129):
        for case in (*CASES, "restricted"):
            require(metrics(sweep[n, "phone", case], case) ==
                    metrics(sweep[n, "sim", case], case), (n, case))
        base, handoff, restricted = [sweep[n, "phone", c] for c in (*CASES, "restricted")]
        require(metrics(base, "decline") == metrics(restricted, "restricted"), n)
        a, b = base["exchange_bytes"], handoff["exchange_bytes"]
        if b < a:
            winners.append(n)
        if n in SIZES:
            times = [median(data[r, n, owner, case]["elapsed_us"] for r in rounds) / 1000
                     for owner, data in zip(OWNERS, (phone, sim)) for case in CASES]
            print(n, a, b, round(100*(1-b/a), 2), *times)
    print("First sustained saving", 1 + max(set(range(7, 129)) - set(winners)))
    failures = [load(root, f"faults-{side}", "owner case", (OWNERS, FAULTS)) for side in OWNERS]
    for owner, case in product(OWNERS, FAULTS):
        for results in failures:
            r = results[owner, case]
            require((r["members"], r["epoch"]) == (2 if case == "remove" else 4, 2), (owner, case))
        print(owner, case, failures[OWNERS.index(owner)][owner, case]["elapsed_us"]/1000, "ms")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
