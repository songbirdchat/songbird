"""Reconcile both ends of a live membership exchange without any group identifiers."""
import csv
from itertools import product
import sys


def load(path):
    rows = {}
    with open(path, newline="") as stream:
        for record in csv.DictReader(stream):
            key = int(record.pop("size")), record.pop("owner"), record.pop("case")
            if key in rows:
                raise ValueError(f"duplicate result {key}")
            rows[key] = {k: int(v) for k, v in record.items()}
    keys = product((8, 128, 1024), ("phone", "sim"), ("ready", "decline", "restricted"))
    if set(rows) != set(keys):
        raise ValueError("unexpected or incomplete live matrix")
    return rows


def main(phone_path, sim_path):
    phone, sim = load(phone_path), load(sim_path)
    for key, p in phone.items():
        s = sim[key]
        if (
            p["delegated"] != int(key[2] == "ready")
            or any(p[k] != s[k] for k in ("delegated", "add_bytes", "update_bytes", "exchange_bytes"))
            or p["received"] != s["sent"] or p["sent"] != s["received"]
            or not 0 < p["add_bytes"] < p["exchange_bytes"] < p["sent"] + p["received"]
            or min(p["update_bytes"], p["elapsed_us"], s["elapsed_us"]) <= 0
        ):
            raise ValueError(f"invalid or inconsistent result at {key}")
    print("Both clients agree on 18 cases, 6 handoffs and 12 owner commits.")
    for size, owner in product((8, 128, 1024), ("phone", "sim")):
        data = phone if owner == "phone" else sim
        baseline, optimized = [data[size, owner, case] for case in ("decline", "ready")]
        saved = [100 * (1 - optimized[k] / baseline[k]) for k in
                 ("add_bytes", "exchange_bytes", "update_bytes")]
        print(size, owner, "saved % (commit, exchange, next update)", *(round(x, 2) for x in saved),
              "owner ms", baseline["elapsed_us"]/1000, optimized["elapsed_us"]/1000)


if __name__ == "__main__":
    main(*sys.argv[1:])
