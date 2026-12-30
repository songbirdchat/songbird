#!/usr/bin/env python3
"""Release the apps to every tester: TestFlight (public link included) and Play internal testing.

  release-testers.py check                    only read: do the store credentials work, who has what
  release-testers.py bump                     raise both build numbers, for you to commit
  release-testers.py all --notes notes.txt    build, check, upload and publish both apps
  release-testers.py ios|android --notes ...  one of them

Run it again after any failure. It asks the stores what they already have and does only the rest.
Setup is in docs/RUNBOOKS/delivery.md, "Releasing to every tester". Needs only Python and openssl.
"""
import argparse
import base64
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
SECRETS = Path.home() / ".songbird-secrets"
OUT = ROOT / "target/release-testers"
PROJECT = ROOT / "apps/ios-native/project.yml"
GRADLE = ROOT / "apps/android-native/app/build.gradle.kts"
BUNDLE = ROOT / "apps/android-native/app/build/outputs/bundle/release/app-release.aab"

APPLE = "https://api.appstoreconnect.apple.com/v1"
APPLE_APP = "6844226833"
TEAM = "69QGT49729"
PLAY = "https://androidpublisher.googleapis.com"
PACKAGE = "chat.songbird.app"
UPLOAD_CERT = ("78:EF:FE:31:AC:54:FC:9E:C2:68:43:AF:21:5B:D2:E3:"
               "82:3E:D9:CE:E8:9B:08:19:F5:C3:20:78:48:80:FB:D6")
# Google's documentation calls the internal testing track "qa"; its API has also said "internal".
INTERNAL = ("internal", "qa")
LANGUAGE = "en-US"
NOTES_LIMIT = 500  # Google Play's, the smaller of the two.
APPLE_WAIT = 90 * 60


class StoreError(Exception):
    """A store's answer, without anything that was sent to it."""

    def __init__(self, status, message):
        super().__init__(f"HTTP {status}: {message}")
        self.status = status


def b64(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=")


def der_to_raw(der):
    """An ECDSA P-256 signature as openssl writes it, in the fixed 64 bytes a token needs."""
    if len(der) < 8 or der[0] != 0x30 or der[1] != len(der) - 2:
        raise ValueError("not a DER signature")
    at, out = 2, b""
    for _ in range(2):
        size = der[at + 1]
        number = der[at + 2:at + 2 + size].lstrip(b"\0")
        if der[at] != 0x02 or len(number) > 32:
            raise ValueError("not a P-256 signature")
        out += number.rjust(32, b"\0")
        at += 2 + size
    return out


def sign(key, message):
    """Sign with SHA-256. The key goes through a pipe, never an argument or a file."""
    read, write = os.pipe()
    try:
        os.write(write, key)  # A PEM key is far smaller than a pipe's buffer.
        os.close(write)
        write = None
        done = subprocess.run(["openssl", "dgst", "-sha256", "-sign", f"/dev/fd/{read}"],
                              input=message, capture_output=True, pass_fds=[read])
    finally:
        os.close(read)
        if write is not None:
            os.close(write)
    if done.returncode:
        sys.exit("openssl could not sign with a store key. Is the file complete?")
    return done.stdout


def token(key, header, claims):
    text = b".".join(b64(json.dumps(part, separators=(",", ":")).encode())
                     for part in (header, claims))
    signature = sign(key, text)
    if header["alg"] == "ES256":
        signature = der_to_raw(signature)
    return (text + b"." + b64(signature)).decode()


def complaint(raw):
    """The store's own words about what was wrong."""
    try:
        data = json.loads(raw)
        if "errors" in data:
            return "; ".join(e.get("detail") or e.get("title") or "?" for e in data["errors"])
        error = data["error"]
        return error["message"] if isinstance(error, dict) else data.get("error_description", error)
    except (ValueError, KeyError, TypeError, AttributeError):
        return "no readable answer"


def http(method, url, headers, body=None, timeout=60):
    """One request. Only reads are repeated: a write that got lost is looked up, not sent twice."""
    for attempt in range(4 if method == "GET" else 1):
        if attempt:
            time.sleep(2 ** attempt)
        try:
            request = urllib.request.Request(url, data=body, method=method, headers=headers)
            with urllib.request.urlopen(request, timeout=timeout) as answer:
                raw = answer.read()
                return json.loads(raw) if raw else {}
        except urllib.error.HTTPError as error:
            failed = StoreError(error.code, complaint(error.read()))
            if error.code < 500 and error.code != 429:
                raise failed from None
        except (urllib.error.URLError, TimeoutError, ConnectionError) as error:
            failed = StoreError(0, f"no answer ({type(error).__name__})")
    raise failed


def private(path):
    """Read a credential, refusing one that other accounts on this computer can read."""
    if not path.is_file():
        sys.exit(f"Missing {path}. See \"Releasing to every tester\" in docs/RUNBOOKS/delivery.md.")
    if path.stat().st_mode & 0o077:
        sys.exit(f"{path} can be read by others. Run: chmod 600 {path}")
    return path.read_bytes()


class Apple:
    def __init__(self, send=http, folder=SECRETS / "appstore"):
        self.send, self.folder = send, folder
        self.made, self.bearer = 0, None

    def credentials(self):
        keys = sorted(self.folder.glob("AuthKey_*.p8"))
        if len(keys) != 1:
            sys.exit(f"Expected one AuthKey_*.p8 in {self.folder}, found {len(keys)}. "
                     "See \"Releasing to every tester\" in docs/RUNBOOKS/delivery.md.")
        return keys[0], keys[0].stem.removeprefix("AuthKey_"), \
            private(self.folder / "issuer").decode().strip()

    def call(self, method, path, body=None):
        if time.time() - self.made > 600:  # Apple refuses tokens older than 20 minutes.
            path_, key, issuer = self.credentials()
            now = int(time.time())
            self.bearer = token(private(path_), {"alg": "ES256", "kid": key, "typ": "JWT"},
                                {"iss": issuer, "iat": now, "exp": now + 1100,
                                 "aud": "appstoreconnect-v1"})
            self.made = now
        headers = {"Authorization": f"Bearer {self.bearer}"}
        if body is not None:
            headers["Content-Type"] = "application/json"
            body = json.dumps(body).encode()
        return self.send(method, APPLE + path, headers, body)

    def build(self, number):
        query = urllib.parse.urlencode({"filter[app]": APPLE_APP, "filter[version]": number,
                                        "limit": 1})
        found = self.call("GET", f"/builds?{query}")["data"]
        return found[0] if found else None

    def groups(self):
        return self.call("GET", f"/apps/{APPLE_APP}/betaGroups?limit=200")["data"]

    def in_group(self, build, group):
        query = urllib.parse.urlencode({"filter[id]": build, "filter[betaGroups]": group})
        return bool(self.call("GET", f"/builds?{query}")["data"])

    def beta(self, build):
        return self.call("GET", f"/builds/{build}/buildBetaDetail")["data"]

    def wait(self, number, sleep=time.sleep, patience=APPLE_WAIT):
        """Until Apple has finished with the upload. A fresh upload takes minutes to appear."""
        said = None
        for _ in range(patience // 30):
            build = self.build(number)
            state = build["attributes"]["processingState"] if build else "not listed yet"
            if state == "VALID":
                return build["id"]
            if state in ("FAILED", "INVALID"):
                sys.exit(f"Apple rejected build {number} ({state}). App Store Connect says why.")
            if state != said:
                print(f"  Apple: build {number} {state.lower()}")
                said = state
            sleep(30)
        sys.exit(f"Apple is still processing build {number}. Run the same command again later.")

    def notes(self, build, text):
        there = self.call("GET", f"/builds/{build}/betaBuildLocalizations")["data"]
        mine = next((n for n in there if n["attributes"]["locale"] == LANGUAGE), None)
        if mine and mine["attributes"].get("whatsNew") == text:
            return
        if mine:
            self.call("PATCH", f"/betaBuildLocalizations/{mine['id']}", {"data": {
                "type": "betaBuildLocalizations", "id": mine["id"],
                "attributes": {"whatsNew": text}}})
        else:
            self.call("POST", "/betaBuildLocalizations", {"data": {
                "type": "betaBuildLocalizations",
                "attributes": {"locale": LANGUAGE, "whatsNew": text},
                "relationships": {"build": {"data": {"type": "builds", "id": build}}}}})

    def publish(self, build, text, sleep=time.sleep):
        """Give the build to every group, and send it to Apple's beta review if that's needed."""
        self.notes(build, text)
        outside = False
        for group in self.groups():
            about = group["attributes"]
            outside |= not about["isInternalGroup"]
            if not about.get("hasAccessToAllBuilds") and not self.in_group(build, group["id"]):
                self.call("POST", f"/builds/{build}/relationships/betaGroups",
                          {"data": [{"type": "betaGroups", "id": group["id"]}]})
            kind = "internal" if about["isInternalGroup"] else "outside"
            print(f"  TestFlight group {about['name']} ({kind}): has the build")
        if not outside:
            return "no outside group"
        detail = self.beta(build)
        if not detail["attributes"].get("autoNotifyEnabled"):
            self.call("PATCH", f"/buildBetaDetails/{detail['id']}", {"data": {
                "type": "buildBetaDetails", "id": detail["id"],
                "attributes": {"autoNotifyEnabled": True}}})
        state = detail["attributes"]["externalBuildState"]
        if state == "READY_FOR_BETA_SUBMISSION":
            self.call("POST", "/betaAppReviewSubmissions", {"data": {
                "type": "betaAppReviewSubmissions",
                "relationships": {"build": {"data": {"type": "builds", "id": build}}}}})
            for _ in range(10):  # Apple can take a moment to show the submission.
                state = self.beta(build)["attributes"]["externalBuildState"]
                if state != "READY_FOR_BETA_SUBMISSION":
                    break
                sleep(3)
        if state in ("BETA_REJECTED", "MISSING_EXPORT_COMPLIANCE", "EXPIRED",
                     "PROCESSING_EXCEPTION", "READY_FOR_BETA_SUBMISSION"):
            sys.exit(f"Outside testers don't have the build: Apple says {state}. "
                     "Look at it in App Store Connect.")
        return state


class Play:
    def __init__(self, send=http, path=SECRETS / "play-release.json"):
        self.send, self.path, self.bearer = send, path, None

    def call(self, method, path, body=None, kind="application/json", size=None, timeout=60):
        if self.bearer is None:
            account = json.loads(private(self.path))
            now = int(time.time())
            grant = token(account["private_key"].encode(), {"alg": "RS256", "typ": "JWT"}, {
                "iss": account["client_email"], "aud": "https://oauth2.googleapis.com/token",
                "scope": "https://www.googleapis.com/auth/androidpublisher",
                "iat": now, "exp": now + 3600})
            self.bearer = self.send(
                "POST", "https://oauth2.googleapis.com/token",
                {"Content-Type": "application/x-www-form-urlencoded"},
                urllib.parse.urlencode({
                    "grant_type": "urn:ietf:params:oauth:grant-type:jwt-bearer",
                    "assertion": grant}).encode())["access_token"]
        headers = {"Authorization": f"Bearer {self.bearer}"}
        if body is not None:
            headers["Content-Type"] = kind
        if size is not None:
            headers["Content-Length"] = str(size)
        elif body is not None:
            body = json.dumps(body).encode()
        elif method == "POST":
            body = b""
        return self.send(method, PLAY + path, headers, body, timeout)

    def edit(self, work):
        """Run `work` in an edit. Nothing in one reaches testers unless `work` commits it."""
        edits = f"/androidpublisher/v3/applications/{PACKAGE}/edits"
        edit = f"{edits}/{self.call('POST', edits, {})['id']}"
        committed = False
        try:
            result, committed = work(edit)
            return result
        finally:
            if not committed:
                try:
                    self.call("DELETE", edit)
                except StoreError:
                    pass  # Google drops an unused edit by itself.

    def track(self, edit):
        for track in self.call("GET", f"{edit}/tracks").get("tracks", []):
            if track["track"] in INTERNAL:
                return track
        sys.exit("Google Play shows no internal testing track to this account.")

    @staticmethod
    def live(track):
        return max((int(code) for release in track.get("releases", [])
                    if release.get("status") == "completed"
                    for code in release.get("versionCodes", [])), default=0)

    def newest(self):
        return self.edit(lambda edit: (self.live(self.track(edit)), False))

    def publish(self, bundle, number, name, text):
        def work(edit, status):
            track = self.track(edit)
            if self.live(track) >= number:
                return "already there", False
            known = self.call("GET", f"{edit}/bundles").get("bundles", [])
            if not any(int(b["versionCode"]) == number for b in known):
                with bundle.open("rb") as file:
                    sent = self.call("POST", f"/upload{edit}/bundles?uploadType=media", file,
                                     "application/octet-stream", bundle.stat().st_size, 900)
                if int(sent["versionCode"]) != number:
                    sys.exit(f"The bundle holds version {sent['versionCode']}, not {number}. "
                             "Nothing was published.")
            self.call("PUT", f"{edit}/tracks/{track['track']}", {
                "track": track["track"],
                "releases": [{"name": f"{number} ({name})", "versionCodes": [str(number)],
                              "status": status,
                              "releaseNotes": [{"language": LANGUAGE, "text": text}]}]})
            self.call("POST", f"{edit}:commit")
            return status, True

        try:
            return self.edit(lambda edit: work(edit, "completed"))
        except StoreError as error:
            # Until the store page has passed Google's first review, Google may take only drafts
            # from this API. The last click then stays in the Play Console.
            if "draft app" not in str(error):
                raise
            return self.edit(lambda edit: work(edit, "draft"))


def versions(project=None, gradle=None):
    project = PROJECT.read_text() if project is None else project
    gradle = GRADLE.read_text() if gradle is None else gradle
    ios = set(re.findall(r'CURRENT_PROJECT_VERSION: "(\d+)"', project))
    code = re.findall(r"^\s*versionCode = (\d+)$", gradle, re.M)
    name = re.findall(r'^\s*versionName = "([^"]+)"$', gradle, re.M)
    if len(ios) != 1 or len(code) != 1 or len(name) != 1:
        sys.exit("The build numbers in project.yml or build.gradle.kts disagree or are missing.")
    return int(ios.pop()), int(code[0]), name[0]


def bumped(project, gradle):
    ios, code, _ = versions(project, gradle)
    return (project.replace(f'CURRENT_PROJECT_VERSION: "{ios}"',
                            f'CURRENT_PROJECT_VERSION: "{ios + 1}"'),
            re.sub(rf"^(\s*versionCode = ){code}$", rf"\g<1>{code + 1}", gradle, flags=re.M))


def read_notes(path):
    text = path.read_text().strip()
    if not text or len(text) > NOTES_LIMIT:
        sys.exit(f"The notes must have 1 to {NOTES_LIMIT} characters; {path} has {len(text)}.")
    return text


def run(what, command, env=None):
    """Run a build step with its output in a file, so the terminal shows only the steps."""
    OUT.mkdir(parents=True, exist_ok=True)
    log = OUT / (re.sub(r"\W+", "-", what.lower()) + ".log")
    print(f"  {what}")
    with log.open("wb") as file:
        done = subprocess.run([str(c) for c in command], cwd=ROOT, stdout=file,
                              stderr=subprocess.STDOUT, env=env)
    if done.returncode:
        sys.exit(f"{what} failed. The end of {log}:\n"
                 + "\n".join(log.read_text(errors="replace").splitlines()[-20:]))
    return log


def clean_env():
    env = dict(os.environ)
    for name in ("SONGBIRD_DEV_BACKEND", "SONGBIRD_DEV_ENDPOINT", "SONGBIRD_KT_LOG_KEY",
                 "SONGBIRD_KT_VRF_KEY"):
        env.pop(name, None)
    return env


def committed():
    if subprocess.run(["git", "status", "--porcelain"], cwd=ROOT, capture_output=True,
                      check=True).stdout.strip():
        sys.exit("Commit your changes first: testers should get a build that exists in git.")


def tools(ios, android):
    """Say what's missing now, not after half an hour of building."""
    needed = {"cmake": "cmake"}
    if "PROTOC" not in os.environ:
        needed["protoc"] = "protobuf"
    if ios:
        needed |= {"xcodebuild": "Xcode from the App Store", "xcodegen": "xcodegen"}
    if android:
        needed |= {"gradle": "gradle"}
    missing = [formula for tool, formula in needed.items() if shutil.which(tool) is None]
    if missing:
        sys.exit("Install first (brew install ...): " + ", ".join(missing))


PINS = ("python3", "scripts/check-testflight-kt.py")


def build_ios():
    """Signed by the account signed in to Xcode, so the App Store Connect key never needs to."""
    env, archive = clean_env(), OUT / "Songbird.xcarchive"
    signing = ["-allowProvisioningUpdates"]
    run("iPhone core", ["scripts/build-core.sh", "ios", "testflight"], env)
    run("iPhone project", ["xcodegen", "generate", "--spec", PROJECT], env)
    run("iPhone archive", ["xcodebuild", "-project", PROJECT.with_name("Songbird.xcodeproj"),
                           "-scheme", "Songbird", "-configuration", "Release", "-destination",
                           "generic/platform=iOS", "-archivePath", archive, *signing, "archive"],
        env)
    run("iPhone key check", [*PINS, "--app", archive / "Products/Applications/Songbird.app"], env)
    options = OUT / "ExportOptions.plist"
    options.write_text(f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>method</key><string>app-store-connect</string>
<key>destination</key><string>upload</string>
<key>teamID</key><string>{TEAM}</string>
<key>signingStyle</key><string>automatic</string>
<key>manageAppVersionAndBuildNumber</key><false/>
</dict></plist>
""")
    return lambda: run("iPhone upload", ["xcodebuild", "-exportArchive", "-archivePath", archive,
                                         "-exportOptionsPlist", options, "-exportPath",
                                         OUT / "export", *signing], env)


def build_android():
    env = clean_env()
    pins = json.loads((ROOT / "config/testflight/kt.json").read_text())
    env.setdefault("ANDROID_HOME", "/opt/homebrew/share/android-commandlinetools")
    env.setdefault("JAVA_HOME", "/opt/homebrew/opt/openjdk@21")
    env |= {"SONGBIRD_KT_LOG_KEY": pins["log"], "SONGBIRD_KT_VRF_KEY": pins["vrf"]}
    run("Android core", ["scripts/build-core.sh", "android"], env)
    password = subprocess.run(["security", "find-generic-password", "-a", "songbird", "-s",
                               "songbird-android-upload-keystore", "-w"],
                              capture_output=True, text=True)
    if password.returncode:
        sys.exit("The upload keystore's password isn't in the Keychain (android-testers.md).")
    run("Android bundle", ["gradle", "--no-daemon", "--no-configuration-cache", "-p",
                           "apps/android-native", "bundleRelease"],
        env | {"SONGBIRD_ANDROID_KEYSTORE": str(SECRETS / "songbird-android-upload.jks"),
               "SONGBIRD_ANDROID_KEY_ALIAS": "upload",
               "SONGBIRD_ANDROID_KEYSTORE_PASSWORD": password.stdout.rstrip("\n")})
    run("Android key check", [*PINS, "--aab", BUNDLE], env)
    signer = run("Android signature", [Path(env["JAVA_HOME"]) / "bin/keytool", "-printcert",
                                       "-jarfile", BUNDLE], env).read_text()
    if UPLOAD_CERT not in signer:
        sys.exit("The Android bundle isn't signed with the Play upload key.")


def check(apple, play):
    number, code, _ = versions()
    print(f"This checkout: iPhone {number}, Android {code}")
    build = apple.build(number)
    for group in apple.groups():
        has = bool(build) and (group["attributes"].get("hasAccessToAllBuilds")
                               or apple.in_group(build["id"], group["id"]))
        print(f"  TestFlight group {group['attributes']['name']}: "
              + (f"has {number}" if has else f"doesn't have {number}"))
    if build:
        state = apple.beta(build["id"])["attributes"]
        print(f"  Apple: your team {state['internalBuildState']}, "
              f"outside testers {state['externalBuildState']}")
    print(f"  Play internal testing: {play.newest()}")


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=("check", "bump", "ios", "android", "all"))
    parser.add_argument("--notes", type=Path, help="what testers should know, up to 500 characters")
    args = parser.parse_args()
    if args.what == "bump":
        project, gradle = bumped(PROJECT.read_text(), GRADLE.read_text())
        PROJECT.write_text(project)
        GRADLE.write_text(gradle)
        print("Now iPhone {}, Android {}. Commit this.".format(*versions()))
        return
    apple, play = Apple(), Play()
    if args.what == "check":
        check(apple, play)
        return
    if args.notes is None:
        parser.error("--notes is needed to publish")
    text = read_notes(args.notes)
    number, code, name = versions()
    ios, android = args.what in ("ios", "all"), args.what in ("android", "all")

    # Ask the stores first. It also proves the credentials work before an hour of building.
    upload_ios = ios and apple.build(number) is None
    upload_android = android and play.newest() < code
    send = None
    if upload_ios or upload_android:
        tools(upload_ios, upload_android)
        committed()
        run("Live server keys", [*PINS, "--live"], clean_env())
        # One after the other: both cores are built in the same folder.
        send = build_ios() if upload_ios else None
        if upload_android:
            build_android()
    unfinished = False
    if send:
        send()
    if android:
        state = play.publish(BUNDLE, code, name, text) if upload_android else "already there"
        unfinished = state == "draft"
        print(f"  Play internal testing {code}: " + (
            "uploaded as a draft. Open Play Console > Internal testing and publish it there"
            if unfinished else "published" if state == "completed" else state))
    if ios:
        state = apple.publish(apple.wait(number), text)
        print(f"  TestFlight {number} for outside testers: {state}")
    if unfinished:
        sys.exit(1)


if __name__ == "__main__":
    try:
        main()
    except StoreError as problem:
        sys.exit(f"The store refused: {problem}\nRun the same command again once it's fixed.")
