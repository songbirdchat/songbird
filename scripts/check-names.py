"""Validate branch names and pull request titles locally and in CI."""

import re
import sys

TYPES = "feat|fix|perf|refactor|test|docs|build|ci|chore|style|revert"
SLUG = r"[a-z0-9]+(?:-[a-z0-9]+)*"
BRANCH = re.compile(rf"({TYPES})/{SLUG}", re.ASCII)
TITLE = re.compile(rf"({TYPES})(?:\({SLUG}\))?!?: (\S.*\S)")


def validate(branch, title=None):
    ref = BRANCH.fullmatch(branch)
    if not ref or len(branch) > 80:
        raise ValueError("Use type/short-description (up to 80 characters), e.g. fix/delivery-retry")
    if title is None:
        return
    match = TITLE.fullmatch(title)
    if not match or not title.isprintable() or "  " in title or len(title) > 72:
        raise ValueError("Use type(scope): subject or type: subject (up to 72 characters)")
    if match[1] != ref[1]:
        raise ValueError("Use the branch type at the start of the pull request title")
    if len(match[2]) < 8 or title.endswith(".") or not any(c.isalpha() for c in match[2]):
        raise ValueError("Write a descriptive subject of at least eight characters without a final period")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        sys.exit("Usage: python3 scripts/check-names.py BRANCH [TITLE]")
    try:
        validate(*sys.argv[1:])
    except ValueError as error:
        sys.exit(f"{error}. See CONTRIBUTING.md.")
