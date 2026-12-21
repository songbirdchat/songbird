"""Check the membership access experiment and print medians. CSV on stdin."""
import csv
from itertools import product
from statistics import median
import sys

CASES = (
    "owner", "early", "distributed", "intermittent", "offline",
    "members", "members_half", "open", "open_half",
)
SIZES = (8, 128, 1024)
SETUPS = ("bulk", "waves")
TRIALS = (1, 2, 3)


def load(stream):
    data = {}
    for raw in csv.DictReader(stream):
        key = raw.pop("case"), raw.pop("setup"), int(raw.pop("size")), int(raw.pop("trial"))
        if key in data:
            raise ValueError(f"duplicate trial {key}")
        data[key] = {k: int(v) for k, v in raw.items()}
    if data.keys() != set(product(CASES, SETUPS, SIZES, TRIALS)):
        raise ValueError("unexpected or incomplete trial matrix")
    return data


def check(data):
    for (case, setup, n, trial), row in data.items():
        ref = data["owner", setup, n, trial]
        cycles = min(n // 4, 8)
        batches = 1 if setup == "bulk" else max(2, n // 64)
        updates = min(n // 2, 16) + 4
        if not (
            row["updates"] == updates
            and row["commits"] == batches + updates + 2 * cycles
            and 0 <= row["other_setup"] < batches
            and 0 <= row["other_removes"] <= cycles
            and 0 <= row["other_adds"] <= cycles
            and 0 < row["churn_bytes"] + row["setup_bytes"] < row["total_bytes"]
        ):
            raise ValueError(f"event count or byte mismatch in {case}")
        if case in ("owner", "members", "members_half", "offline") and row["other_removes"]:
            raise ValueError("removal delegated without available admin")
        if case == "offline":
            if row["replayed"] != 3 * (2 * cycles + 1):
                raise ValueError("missing deferred delivery")
            if any(row[k] != ref[k] for k in row if k not in ("replayed", "replay_bytes")):
                raise ValueError("offline fallback changed workload")
        intermittent = case in ("intermittent", "offline", "members_half", "open_half")
        if (row["replayed"] > 0) != intermittent or (row["replay_bytes"] > 0) != intermittent:
            raise ValueError("unexpected replay accounting")
        if case == "members_half" and n > 8 and row["other_adds"] != cycles // 2:
            raise ValueError("unexpected member fallback schedule")
        # A self-update contributes one upload and n-1 downloads.
        # Remove the final probe to check that catch-up never inflates traffic.
        def before_churn(r):
            return r["total_bytes"] - r["churn_bytes"] - r["final"] * n

        if not row["other_setup"]:
            if before_churn(row) != before_churn(ref):
                raise ValueError("pre-churn cost mismatch")
            for k in ("fresh", "creator", "distant", "setup_bytes"):
                if row[k] != ref[k]:
                    raise ValueError("different pre-churn histories")


def main():
    data = load(sys.stdin)
    check(data)
    print(f"{len(data)} trials, {sum(r['commits'] for r in data.values())} commits")
    print("size setup case fresh creator final churn_GB total_GB change_pct")
    for n, setup, case in product(SIZES, SETUPS, CASES):
        rows = [data[case, setup, n, trial] for trial in TRIALS]
        ref = median(data["owner", setup, n, trial]["total_bytes"] for trial in TRIALS)
        fresh, creator, final, churn, total = (
            median(row[k] for row in rows)
            for k in ("fresh", "creator", "final", "churn_bytes", "total_bytes")
        )
        print(n, setup, case, fresh, creator, final,
              f"{churn/1e9:.5f} {total/1e9:.5f} {(total/ref-1)*100:.2f}")


if __name__ == "__main__":
    main()
