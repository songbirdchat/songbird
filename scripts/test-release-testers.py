#!/usr/bin/env python3
"""Offline tests of release-testers.py: both stores are stand-ins that keep state."""
import base64
import contextlib
import io
import json
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
import urllib.parse

ROOT = Path(__file__).resolve().parents[1]
M = runpy.run_path(str(Path(__file__).with_name("release-testers.py")))
StoreError = M["StoreError"]


def quiet(work, *args, **kwargs):
    with contextlib.redirect_stdout(io.StringIO()):
        return work(*args, **kwargs)


class AppStore:
    """App Store Connect, as far as the script uses it."""

    def __init__(self, states=("VALID",), external="READY_FOR_BETA_SUBMISSION"):
        self.states, self.external = list(states), external
        self.notes, self.notify, self.writes, self.lose = None, False, [], None
        self.groups = {"in": (True, True), "team": (True, False), "public": (False, False)}
        self.has, self.stale = set(), 0

    def __call__(self, method, url, headers, body=None, timeout=60):
        path = url.removeprefix(M["APPLE"])
        body = json.loads(body) if body else None
        if method != "GET":
            self.writes.append((method, path))
        answer = self.answer(method, path, body)
        if method != "GET" and self.lose and self.lose in path:
            self.lose = None
            raise StoreError(0, "no answer (TimeoutError)")
        return answer

    def answer(self, method, path, body):
        where, _, query = path.partition("?")
        query = dict(urllib.parse.parse_qsl(query))
        if where == "/builds" and "filter[betaGroups]" in query:
            return {"data": [{"id": "b"}] if query["filter[betaGroups]"] in self.has else []}
        if where == "/builds":
            state = self.states.pop(0) if len(self.states) > 1 else self.states[0]
            return {"data": [{"id": "b", "attributes": {"processingState": state}}]
                    if state else []}
        if where.endswith("/betaGroups") and method == "GET":
            return {"data": [{"id": name, "attributes": {
                "name": name, "isInternalGroup": inside, "hasAccessToAllBuilds": every}}
                for name, (inside, every) in self.groups.items()]}
        if where == "/builds/b/relationships/betaGroups":
            self.has |= {group["id"] for group in body["data"]}
            return {}
        if where == "/builds/b/betaBuildLocalizations":
            return {"data": [{"id": "n", "attributes": {"locale": "en-US",
                                                        "whatsNew": self.notes}}]}
        if where == "/betaBuildLocalizations/n":
            self.notes = body["data"]["attributes"]["whatsNew"]
            return {}
        if where == "/builds/b/buildBetaDetail":
            state = self.external
            if state == "WAITING_FOR_BETA_REVIEW" and self.stale:
                self.stale -= 1
                state = "READY_FOR_BETA_SUBMISSION"
            return {"data": {"id": "d", "attributes": {
                "autoNotifyEnabled": self.notify, "internalBuildState": "IN_BETA_TESTING",
                "externalBuildState": state}}}
        if where == "/buildBetaDetails/d":
            self.notify = body["data"]["attributes"]["autoNotifyEnabled"]
            return {}
        if where == "/betaAppReviewSubmissions":
            assert "public" in self.has, "submitted before the outside group had the build"
            self.external = "WAITING_FOR_BETA_REVIEW"
            return {}
        raise AssertionError(f"unexpected {method} {path}")


def apple(store):
    client = M["Apple"](store)
    client.bearer, client.made = "test", float("inf")
    return client


class TestFlight(unittest.TestCase):
    def test_every_group_gets_the_build_and_the_public_link_goes_to_review(self):
        store = AppStore()
        self.assertEqual(quiet(apple(store).publish, "b", "notes"), "WAITING_FOR_BETA_REVIEW")
        self.assertEqual(store.has, {"team", "public"})  # "in" gets every build by itself.
        self.assertEqual((store.notes, store.notify), ("notes", True))

    def test_a_second_run_changes_nothing(self):
        store = AppStore()
        quiet(apple(store).publish, "b", "notes")
        store.writes.clear()
        for state in ("WAITING_FOR_BETA_REVIEW", "IN_BETA_REVIEW", "BETA_APPROVED",
                      "IN_BETA_TESTING"):
            store.external = state
            self.assertEqual(quiet(apple(store).publish, "b", "notes"), state)
        self.assertEqual(store.writes, [])

    def test_a_lost_answer_at_any_step_is_repaired_by_running_again(self):
        for step in ("betaBuildLocalizations", "relationships", "buildBetaDetails",
                     "betaAppReviewSubmissions"):
            store = AppStore()
            store.lose = step
            with self.assertRaises(StoreError):
                quiet(apple(store).publish, "b", "notes")
            self.assertEqual(quiet(apple(store).publish, "b", "notes"), "WAITING_FOR_BETA_REVIEW")
            self.assertEqual(store.has, {"team", "public"})
            sent = [path for _, path in store.writes if path == "/betaAppReviewSubmissions"]
            self.assertEqual(len(sent), 1)

    def test_a_submission_apple_shows_late_is_not_called_a_failure(self):
        store = AppStore()
        store.stale = 2
        self.assertEqual(quiet(apple(store).publish, "b", "notes", lambda _: None),
                         "WAITING_FOR_BETA_REVIEW")
        store = AppStore()
        store.stale = 1000
        with self.assertRaises(SystemExit):
            quiet(apple(store).publish, "b", "notes", lambda _: None)

    def test_a_refused_build_is_never_reported_as_released(self):
        for state in ("BETA_REJECTED", "MISSING_EXPORT_COMPLIANCE", "EXPIRED"):
            with self.assertRaises(SystemExit):
                quiet(apple(AppStore(external=state)).publish, "b", "notes")

    def test_waits_for_apple_to_list_and_process_the_upload(self):
        store = AppStore([None, None, "PROCESSING", "VALID"])
        slept = []
        self.assertEqual(quiet(apple(store).wait, 19, slept.append), "b")
        self.assertEqual(len(slept), 3)
        for state in ("FAILED", "INVALID", "PROCESSING"):
            with self.assertRaises(SystemExit):
                quiet(apple(AppStore([state])).wait, 19, slept.append, 90)


class PlayStore:
    """The Play Developer API: an edit is a copy, and only a commit makes it real."""

    def __init__(self, live=14, name="internal", bundle=15, draft_app=False):
        self.name, self.bundle, self.draft_app = name, bundle, draft_app
        self.releases = [{"status": "completed", "versionCodes": [str(live)]}]
        self.edits, self.bundles, self.uploads, self.lose = {}, set(), 0, False

    def __call__(self, method, url, headers, body=None, timeout=60):
        path = url.removeprefix(M["PLAY"]).split("?")[0]
        base = "/androidpublisher/v3/applications/chat.songbird.app/edits"
        if path == base:
            self.edits["e"] = list(self.releases)
            return {"id": "e"}
        if path.startswith("/upload"):
            self.uploads += 1
            assert headers["Content-Length"] == str(len(body.read()))
            self.bundles.add(self.bundle)
            return {"versionCode": self.bundle}
        step = path.removeprefix(base)
        if step == "/e/bundles":
            return {"bundles": [{"versionCode": code} for code in self.bundles]}
        if step == "/e/tracks":
            return {"tracks": [{"track": "production"},
                               {"track": self.name, "releases": self.edits["e"]}]}
        if step == f"/e/tracks/{self.name}":
            self.edits["e"] = json.loads(body)["releases"]
            return {}
        if step == "/e:commit":
            if self.draft_app and self.edits["e"][0]["status"] != "draft":
                raise StoreError(400, "Only releases with status draft may be created on draft app.")
            self.releases = self.edits.pop("e")
            if self.lose:
                self.lose = False
                raise StoreError(0, "no answer (TimeoutError)")
            return {}
        if (method, step) == ("DELETE", "/e"):
            if self.edits.pop("e", None) is None:
                raise StoreError(404, "gone")
            return {}
        raise AssertionError(f"unexpected {method} {path}")


def play(store):
    client = M["Play"](store)
    client.bearer = "test"
    return client


class PlayInternal(unittest.TestCase):
    def setUp(self):
        file = tempfile.NamedTemporaryFile(suffix=".aab")
        self.addCleanup(file.close)
        file.write(b"bundle")
        file.flush()
        self.file = Path(file.name)

    def publish(self, store):
        return play(store).publish(self.file, 15, "0.1.1", "notes")

    def test_publishes_whichever_name_the_track_has(self):
        for name in ("internal", "qa"):
            store = PlayStore(name=name)
            self.assertEqual(self.publish(store), "completed")
            self.assertEqual(store.releases[0]["versionCodes"], ["15"])
            self.assertEqual(store.releases[0]["releaseNotes"][0]["text"], "notes")
            self.assertEqual(play(store).newest(), 15)
            self.assertEqual(store.edits, {})

    def test_a_lost_commit_is_not_published_twice(self):
        store = PlayStore()
        store.lose = True
        with self.assertRaises(StoreError):
            self.publish(store)
        self.assertEqual(self.publish(store), "already there")
        self.assertEqual(store.uploads, 1)

    def test_a_wrong_bundle_never_reaches_testers(self):
        store = PlayStore(bundle=14)
        with self.assertRaises(SystemExit):
            self.publish(store)
        self.assertEqual(store.releases[0]["versionCodes"], ["14"])
        self.assertEqual(store.edits, {})

    def test_a_draft_is_called_a_draft(self):
        store = PlayStore(draft_app=True)
        self.assertEqual(self.publish(store), "draft")
        self.assertEqual(store.edits, {})
        self.assertEqual(play(store).newest(), 0)  # Not what testers have.


class Tokens(unittest.TestCase):
    def check(self, algorithm, *generate):
        with tempfile.TemporaryDirectory() as tmp:
            key, public = Path(tmp) / "key", Path(tmp) / "public"
            subprocess.run(["openssl", "genpkey", *generate, "-out", key], check=True,
                           capture_output=True)
            subprocess.run(["openssl", "pkey", "-in", key, "-pubout", "-out", public], check=True)
            for turn in range(20 if algorithm == "ES256" else 1):
                made = M["token"](key.read_bytes(), {"alg": algorithm}, {"turn": turn})
                text, _, signature = made.rpartition(".")
                raw = base64.urlsafe_b64decode(signature + "==")
                if algorithm == "ES256":
                    self.assertEqual(len(raw), 64)
                    raw = to_der(raw)
                (Path(tmp) / "signature").write_bytes(raw)
                subprocess.run(["openssl", "dgst", "-sha256", "-verify", public, "-signature",
                                Path(tmp) / "signature"], input=text.encode(), check=True,
                               capture_output=True)

    def test_apple_token_verifies(self):
        self.check("ES256", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256")

    def test_google_token_verifies(self):
        self.check("RS256", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048")

    def test_a_key_others_can_read_is_refused(self):
        with tempfile.NamedTemporaryFile() as file:
            path = Path(file.name)
            path.chmod(0o644)
            with self.assertRaises(SystemExit):
                M["private"](path)
            path.chmod(0o600)
            self.assertEqual(M["private"](path), b"")


def to_der(raw):
    out = b""
    for part in (raw[:32], raw[32:]):
        number = part.lstrip(b"\0")
        if not number or number[0] & 0x80:
            number = b"\0" + number
        out += b"\x02" + bytes([len(number)]) + number
    return b"\x30" + bytes([len(out)]) + out


class Numbers(unittest.TestCase):
    def test_this_checkout_has_one_number_per_app_and_bump_raises_both(self):
        project, gradle = M["PROJECT"].read_text(), M["GRADLE"].read_text()
        ios, code, name = M["versions"]()
        raised = M["bumped"](project, gradle)
        self.assertEqual(M["versions"](*raised), (ios + 1, code + 1, name))
        self.assertEqual(sum(a != b for a, b in zip(gradle.splitlines(), raised[1].splitlines())),
                         1)
        with self.assertRaises(SystemExit):
            M["versions"](project.replace(f'"{ios}"', f'"{ios + 1}"', 1), gradle)

    def test_notes_fit_both_stores(self):
        with tempfile.NamedTemporaryFile("w") as file:
            for text, fine in (("", False), ("x" * 501, False), ("x" * 500, True)):
                Path(file.name).write_text(text)
                if fine:
                    self.assertEqual(M["read_notes"](Path(file.name)), text)
                else:
                    with self.assertRaises(SystemExit):
                        M["read_notes"](Path(file.name))


if __name__ == "__main__":
    unittest.main()
