#!/usr/bin/env python3
"""Emit a source index or expand the mobile QA backlog. No runtime claims."""
import argparse
import csv
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
REPORT = ROOT / "docs/qa"
SURFACES = {
    "iOS": (
        "apps/ios-native",
        "swift",
        r"struct (\w+)\s*:\s*[^\n{]*\bView\b",
        r"\b(?:Button|Menu|NavigationLink|Picker|Toggle|Slider|Stepper|SecureField|TextField|TextEditor|PhotosPicker|Link|ShareLink|SB(?:Row|Page|Field|SearchField|TextArea|Button|Sheet|Toggle|Card|Switch|IconButton|Slider|Picker)|\w*Gesture|swipeActions|contextMenu|sheet|alert|confirmationDialog|fullScreenCover|accessibilityAction)\b",
    ),
    "Android": (
        "apps/android-native/app/src/main",
        "kt",
        r"@Composable\b(?:(?![{}]).){0,240}?\bfun\s+(?:\w+\.)?(\w+)",
        r"\b(?:\w*Button|\w*TextField|Switch|Slider|Checkbox|\w*Sheet|\w*Dialog|\w*Menu\w*|SB(?:Row|Page|Field|SearchField|TextArea|Button|Sheet|Toggle|Card|Switch|IconButton|Slider|Picker)|clickable|combinedClickable|toggleable|pointerInput|detect\w+Gestures|transformable|draggable|BackHandler|onClick|onLongClick|onDismissRequest|customActions)\b",
    ),
}


STATUSES = {"PASSED", "FAILED", "FIXED AND RETESTED", "BLOCKED", "NOT TESTED"}


def actions(name):
    """Suggested accessibility checks. Confirm applicability on the running app."""
    if name == "view" or name in {"SBPage", "SBCard"}:
        return "enter, return, scroll, restore, rotate, screen reader"
    if re.search("Field|Area|Editor", name):
        return "focus, edit, paste, clear, submit, dismiss keyboard, restore"
    if re.search("Sheet|Menu|Dialog|sheet|alert|Cover|Dismiss|BackHandler", name):
        return "open, cancel, confirm, outside tap, Back, focus return"
    if re.search("Gesture|clickable|Click|Input|swipe|draggable|transformable", name, re.I):
        return "tap, repeat, hold, drag, swipe, pinch, interrupt, accessible action"
    if re.search("Switch|Toggle|toggle|Checkbox|Picker|Slider|Stepper", name):
        return "change, undo, boundaries, disabled, persist, accessible action"
    return "tap, repeat, cancel, disabled, feedback, accessible action"


def controls(out):
    out.writerow(["platform", "path", "line", "symbol", "source", "review checks"])
    for platform, (folder, ext, view, control) in SURFACES.items():
        paths = subprocess.check_output(
            ["git", "ls-files", "--", folder], cwd=ROOT, text=True
        ).splitlines()
        for path in paths:
            if not path.endswith("." + ext) or "/tests/" in path:
                continue
            source = (ROOT / path).read_text()
            for match in re.finditer(view, source, re.S):
                out.writerow([platform, path, source.count("\n", 0, match.start()) + 1,
                              "view", match[1], actions("view")])
            for number, line in enumerate(source.splitlines(), 1):
                line = line.strip()
                if line.startswith(("//", "*", "import ")):
                    continue
                for name in dict.fromkeys(re.findall(control, line)):
                    out.writerow([platform, path, number, name, line, actions(name)])


def matrix(out, focus, platform=None, open_only=False):
    heading = ["id", "platform", "state", "network", "relationship", "status", "evidence"]
    out.writerow(heading + (["journey", "expected"] if open_only else []))
    with (REPORT / "journeys.tsv").open() as source:
        rows = list(csv.DictReader(source, delimiter="\t"))
        journeys = {row["id"]: (row["journey"], row["expected"]) for row in rows}
        if len(journeys) != len(rows) or not all(journeys):
            raise ValueError("Missing or repeated journey ID")
    with (REPORT / "results.tsv").open() as source:
        results = {}
        for row in csv.DictReader(source, delimiter="\t"):
            key = tuple(row[k] for k in ("id", "platform", "state", "network", "relationship"))
            if (key in results or key[0] not in journeys or row["status"] not in STATUSES
                    or not (row["evidence"] or "").strip() or None in row):
                raise ValueError(f"Check result {key}")
            results[key] = (row["status"], row["evidence"])
    with (REPORT / "scenarios.tsv").open() as source:
        cases = list(csv.reader(source, delimiter="\t"))[1:]
    if (len(set(map(tuple, cases))) != len(cases)
            or any(len(case) != 4 or not all(case) for case in cases)):
        raise ValueError("Missing or repeated scenario")
    if platform and not any(case[0] == platform for case in cases):
        raise ValueError(f"Unknown platform {platform}")
    for journey in sorted(journeys):
        for case in cases:
            key = (journey, *case)
            result = results.pop(key, ("NOT TESTED", ""))
            # Validate the entire input even when only one device is selected.
            if (focus and focus != journey) or (platform and case[0] != platform):
                continue
            if open_only and result[0] in {"PASSED", "FIXED AND RETESTED"}:
                continue
            out.writerow([*key, *result, *(journeys[journey] if open_only else ())])
    if results or (focus and focus not in journeys):
        raise ValueError(f"Unknown matrix entries {list(results)} or journey {focus}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--controls", action="store_true")
    parser.add_argument("--journey")
    parser.add_argument("--platform", help="e.g. Android or iOS")
    parser.add_argument("--open", action="store_true", help="Include actions and expectations for failed, blocked and untested rows")
    args = parser.parse_args()
    if args.controls and (args.platform or args.journey or args.open):
        parser.error("--controls is a separate source index and cannot take matrix filters")
    writer = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    if args.controls:
        controls(writer)
    else:
        matrix(writer, args.journey, args.platform, args.open)
