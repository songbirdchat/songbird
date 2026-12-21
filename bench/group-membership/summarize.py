"""Validate the group history CSV on stdin and print per-trial byte totals."""
import csv
import sys
from collections import defaultdict

STRATEGIES = (
    "fixed", "cluster", "four", "mixed", "spread", "focus", "one_extra",
    "maintenance", "relay", "relay_local", "local", "combined", "mixed_combined",
)


def summarize(strategy, size, rows):
    extra = {"one_extra": 1, "maintenance": size.bit_length() - 2}.get(strategy, 0)
    setup = max(2, size // 64)
    phases = (
        ["setup"] * setup + ["fresh"] + ["maintenance"] * extra
        + ["history"] * min(16, size // 2) + ["creator", "distant"]
        + ["remove", "replace"] * min(8, size // 4) + ["after_churn"]
    )
    if [r["phase"] for r in rows] != phases:
        raise ValueError(f"incomplete or out-of-order {strategy} run at {size}")
    members = 1
    commits = defaultdict(int)
    uploads = downloads = setup_downloads = 0
    for i, row in enumerate(rows):
        phase = row["phase"]
        before = members
        if phase == "setup":
            members = (i + 1) * (size // setup)
        elif phase == "remove":
            members -= 1
        elif phase == "replace":
            members += 1
        joins = max(0, members - before)
        commit, tree, welcome = (int(row[k]) for k in ("commit", "tree", "welcome"))
        download = (before - 1) * commit + joins * (tree + welcome)
        if (
            [int(row[k]) for k in ("step", "before", "members", "download")]
            != [i, before, members, download] or commit <= 0
            or (joins and min(tree, welcome) <= 0)
            or (not joins and (tree or welcome))
        ):
            raise ValueError(f"invalid byte or membership counts at step {i}")
        commits[phase] += commit
        uploads += commit + tree + welcome
        downloads += download
        if phase == "setup":
            setup_downloads += download
    return [
        *(commits[k] for k in ("fresh", "history", "maintenance", "creator", "distant",
                               "remove", "replace", "after_churn")),
        setup_downloads, downloads, uploads, downloads + uploads,
    ]


def main():
    groups = defaultdict(list)
    for row in csv.DictReader(sys.stdin):
        groups[row["strategy"], int(row["size"]), int(row["trial"])].append(row)
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(
        "strategy size trial fresh history maintenance creator distant remove replace "
        "after_churn setup_download downloads uploads total".split()
    )
    for size in (8, 128, 1024):
        for strategy in STRATEGIES:
            for trial in (1, 2, 3):
                key = strategy, size, trial
                writer.writerow([*key, *summarize(strategy, size, groups.pop(key))])
    if groups:
        raise ValueError("unexpected runs")


if __name__ == "__main__":
    main()
