"""Acceptance cases for the repository naming rules."""

from runpy import run_path
from pathlib import Path
import unittest

validate = run_path(str(Path(__file__).with_name("check-names.py")))["validate"]


class Names(unittest.TestCase):
    def test_allowed(self):
        validate("build/ios-18")
        validate("docs/handshake", "docs: describe the handshake")
        validate("feat/api-v2", "feat(api-v2)!: remove legacy routes")
        validate("fix/" + "a" * 76, "fix: " + "x" * 67)

    def test_reject_invalid_branches(self):
        for name in ("main", "unknown/a", "feat/", "fix/a/b", "fix/A", "fix/a_b",
                     "fix/-a", "fix/a-", "fix/a--b", "docs/x\n", "fix/" + "a" * 77):
            with self.subTest(branch=name), self.assertRaises(ValueError):
                validate(name)

    def test_reject_invalid_titles(self):
        for title in ("", "fix: wip", "docs: describe changes", "fix(): adjust retry",
                      "fix:  extra space", "fix: end with a period.", "fix: trailing space ",
                      "fix: new\nline", "fix: hidden\u202econtrol", "fix: " + "x" * 68):
            with self.subTest(title=title), self.assertRaises(ValueError):
                validate("fix/retry", title)


if __name__ == "__main__":
    unittest.main()
