"""Tests of main.py, the Decky plugin's backend: downloading Ludonimbus,
checking its signature and having it install itself (or DroidDeck import it),
against a server on this machine and with a shell script as the AppImage; and
finding and starting what is here. Linux only, like Decky: `python3 -m
unittest` in this folder. Never GitHub, Steam, systemd, DroidDeck or the
user's own Ludonimbus."""

import asyncio
import base64
import hashlib
import http.server
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import types
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))


def _no_log(*_):
    pass


decky = types.ModuleType("decky")
decky.logger = types.SimpleNamespace(info=_no_log, warning=_no_log, error=_no_log)
sys.modules["decky"] = decky
sys.path.insert(0, HERE)
import main  # noqa: E402


# A key of these tests' own, and what signs with it (RFC 8032, 5.1.6).
SECRET = bytes(range(32))


def _expand(secret):
    h = hashlib.sha512(secret).digest()
    return (int.from_bytes(h[:32], "little") & ((1 << 254) - 8)) | (1 << 254), h[32:]


def _pack(p):
    z = pow(p[2], -1, main._P)
    x, y = p[0] * z % main._P, p[1] * z % main._P
    return (y | (x & 1) << 255).to_bytes(32, "little")


def public(secret):
    return _pack(main._times(_expand(secret)[0], main._BASE))


def sign(secret, message):
    a, prefix = _expand(secret)
    key = public(secret)
    r = int.from_bytes(hashlib.sha512(prefix + message).digest(), "little") % main._ORDER
    point = _pack(main._times(r, main._BASE))
    k = int.from_bytes(hashlib.sha512(point + key + message).digest(), "little") % main._ORDER
    return point + ((r + k * a) % main._ORDER).to_bytes(32, "little")


def b64(raw):
    return base64.b64encode(raw).decode()


def release_key(secret=SECRET):
    """As tauri.conf.json has a key."""
    return b64(f"untrusted comment: minisign public key\n{b64(b'Ed' + b'12345678' + public(secret))}\n".encode())


def release_signature(data, name, secret=SECRET):
    """As latest.json has a file's signature."""
    file = sign(secret, hashlib.blake2b(data).digest())
    said = f"timestamp:1796435722\tfile:{name}"
    both = sign(secret, file + said.encode())
    text = f"untrusted comment: signature\n{b64(b'ED' + b'12345678' + file)}\ntrusted comment: {said}\n{b64(both)}\n"
    return b64(text.encode())


class Signatures(unittest.TestCase):
    def test_ed25519_as_rfc_8032_has_it(self):
        # 7.1: TEST 1, 2 and 3 (key, message, signature).
        for key, message, signature in [
            (
                "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
                "",
                "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
            ),
            (
                "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
                "72",
                "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
            ),
            (
                "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025",
                "af82",
                "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
            ),
        ]:
            key, message, signature = bytes.fromhex(key), bytes.fromhex(message), bytes.fromhex(signature)
            self.assertTrue(main._signed(key, message, signature))
            self.assertFalse(main._signed(key, message + b"x", signature))
            self.assertFalse(main._signed(key, message, signature[:40] + bytes([signature[40] ^ 1]) + signature[41:]))
            self.assertFalse(main._signed(key, message, bytes(64)))
            # The same signature with the group's order added to its number: refused, as RFC 8032 wants.
            s = int.from_bytes(signature[32:], "little") + main._ORDER
            self.assertFalse(main._signed(key, message, signature[:32] + s.to_bytes(32, "little")))
        self.assertEqual(public(bytes.fromhex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")).hex(), "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")

    def test_the_key_is_the_one_in_app_updates_check(self):
        with open(os.path.join(HERE, "..", "app", "src-tauri", "tauri.conf.json"), encoding="utf-8") as f:
            self.assertEqual(main.KEY, json.load(f)["plugins"]["updater"]["pubkey"])

    def test_a_real_release_is_genuine(self):
        # 1.1.1's latest.json, and the BLAKE2b digest of the file it is about.
        signature = b64(
            "untrusted comment: signature from tauri secret key\n"
            "RUS4/PabmYtfmb1N0nCH9B9AZGixtN3Y0B2upZV+6NQyWzrELd5IX8pS8FCj7PoJZFOBd4/3mcqrVYijO/kfjL53t5i5BA/35AQ=\n"
            "trusted comment: timestamp:1796435722\tfile:Ludonimbus-1.1.1-x86_64.AppImage\n"
            "CQXPwrs69xtyMpAtBChLGvqk/RjivpZ+FIRUXocgHsjBxJB0zHIzwTKRobC2WvOSBIFiIK1GjdiFpfkeqAzSAg==\n".encode()
        )
        digest = bytes.fromhex(
            "eac436c8b97126e342300b335b66354d864228c6e2e43b5bbf3dca33f4d59a2603cc9789a673da3f6fa6532fe30f8ed93f241113c4b861bd45a3530ee0d680ec"
        )
        self.assertTrue(main._genuine(signature, digest, "Ludonimbus-1.1.1-x86_64.AppImage"))
        self.assertFalse(main._genuine(signature, digest, "Ludonimbus-1.2.0-x86_64.AppImage"), "an older release under a newer one's name")
        self.assertFalse(main._genuine(signature, digest[::-1], "Ludonimbus-1.1.1-x86_64.AppImage"), "another file")

    def test_what_isnt_genuine(self):
        name, data = "Ludonimbus-9.0.0-x86_64.AppImage", b"program"
        digest, good = hashlib.blake2b(data).digest(), release_signature(data, name)
        with mock.patch.object(main, "KEY", release_key()):
            self.assertTrue(main._genuine(good, digest, name))
            lines = base64.b64decode(good).decode().splitlines()
            # The comment says another file: the signature over it doesn't fit any more.
            renamed = b64("\n".join([lines[0], lines[1], lines[2].replace("9.0.0", "9.0.1"), lines[3]]).encode())
            self.assertFalse(main._genuine(renamed, digest, "Ludonimbus-9.0.1-x86_64.AppImage"))
            # Of the file itself ("Ed") is not how releases are signed.
            plain = b64("\n".join([lines[0], b64(b"Ed" + base64.b64decode(lines[1])[2:]), *lines[2:]]).encode())
            self.assertFalse(main._genuine(plain, digest, name))
            for broken in ["", "x", b64(b""), b64(b"one\ntwo\nthree\nfour"), b64("\n".join(lines[:3]).encode()), good[:-9], "中"]:
                self.assertFalse(main._genuine(broken, digest, name), broken[:20])
        self.assertFalse(main._genuine(good, digest, name), "signed with another key than the releases'")


class Server:
    """What GitHub has: `files` by path, as whole files or parts of one."""

    def __init__(self):
        self.files = {}
        self.asked = []
        # Bytes after which the connection breaks, one per request; then no more.
        self.cuts = []
        self.redirect = {}
        # Where an answer waits until it is let go on.
        self.hold = None
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                outer.asked.append((self.path, self.headers.get("Range")))
                if self.path in outer.redirect:
                    self.send_response(302)
                    self.send_header("Location", outer.redirect[self.path])
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                data = outer.files.get(self.path)
                if data is None:
                    self.send_error(404)
                    return
                start = int(re.fullmatch(r"bytes=(\d+)-", self.headers.get("Range") or "bytes=0-").group(1))
                if start and start >= len(data):
                    self.send_response(416)
                    self.send_header("Content-Range", f"bytes */{len(data)}")
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                self.send_response(206 if self.headers.get("Range") else 200)
                self.send_header("Content-Length", str(len(data) - start))
                self.end_headers()
                cut = outer.cuts.pop(0) if outer.cuts else None
                body = data[start:] if cut is None else data[start : start + cut]
                self.wfile.write(body[:1000])
                self.wfile.flush()
                if outer.hold is not None and len(body) > 1000:
                    outer.hold.wait(10)
                try:
                    self.wfile.write(body[1000:])
                except OSError:
                    pass
                self.close_connection = True

            def log_message(self, *_):
                pass

        self.http = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.http.server_address[1]}"
        threading.Thread(target=self.http.serve_forever, daemon=True).start()

    def close(self):
        self.http.shutdown()
        self.http.server_close()


class Installing(unittest.TestCase):
    MACHINE = os.uname().machine
    VERSION = "9.1.0"
    NAME = f"Ludonimbus-{VERSION}-{MACHINE}.AppImage"
    FILE = f"/download/v{VERSION}/{NAME}"
    # What stands in for the AppImage: it says what it was told, and "installs" the opener.
    PROGRAM = (
        "#!/bin/sh\n"
        'echo "$@" > "$HOME/told"\n'
        'echo "$0" >> "$HOME/told"\n'
        'env > "$HOME/env"\n'
        'mkdir -p "$HOME/.config/Ludonimbus/bin"\n'
        ': > "$HOME/.config/Ludonimbus/bin/ludonimbus-open"\n'
        "exit 0\n" + "# padding\n" * 2000
    ).encode()

    def setUp(self):
        self.home = tempfile.mkdtemp(prefix="ludo-decky-")
        self.addCleanup(shutil.rmtree, self.home, ignore_errors=True)
        decky.DECKY_USER_HOME = self.home
        decky.DECKY_PLUGIN_RUNTIME_DIR = os.path.join(self.home, "homebrew", "data", "Ludonimbus")
        decky.DECKY_PLUGIN_LOG_DIR = self.home
        self.folder = os.path.join(decky.DECKY_PLUGIN_RUNTIME_DIR, "download")
        self.server = Server()
        self.addCleanup(self.server.close)
        self.started = {"ok": True, "already": False}
        for patch in [
            mock.patch.object(main, "RELEASES", self.server.url),
            mock.patch.object(main, "KEY", release_key()),
            mock.patch.object(main, "PAUSES", (0.01, 0.01)),
            mock.patch.object(main, "FIRST_PAUSES", (0.01,)),
            mock.patch.object(main, "SPARE", 0),
            mock.patch.object(main, "_start", lambda *_: self.started),
            mock.patch.object(main, "DROIDDECK_APPS", os.path.join(self.home, "opt", "appimages", "user")),
            mock.patch.object(main, "DROIDDECK_RUN", os.path.join(self.home, "droiddeck-appimage-run")),
            mock.patch.dict(os.environ, {"LD_LIBRARY_PATH": "/tmp/_MEI1", "LANG": "C.UTF-8", "FEX_APP_CONFIG_LOCATION": "", "DD_LAUNCH_DIR": ""}),
        ]:
            patch.start()
            self.addCleanup(patch.stop)
        os.environ.pop("XDG_CONFIG_HOME", None)
        os.environ.pop("LD_LIBRARY_PATH_ORIG", None)
        decky.DECKY_PLUGIN_VERSION = "1.2.0-rc.51"
        main._installing = main._cancelled = None
        self.release(self.PROGRAM)

    def release(self, program, version=None, signature=None, machine=None):
        version, machine = version or self.VERSION, machine or self.MACHINE
        name = f"Ludonimbus-{version}-{machine}.AppImage"
        self.server.files = {
            "/latest/download/latest.json": json.dumps(
                {"version": version, "platforms": {main.ENTRIES[machine]: {"signature": signature or release_signature(program, name), "url": "https://example.com/elsewhere"}}}
            ).encode(),
            f"/download/v{version}/{name}": program,
        }

    def run_it(self, lang="zh-CN"):
        main._start_install(lang)
        return self.wait()

    def wait(self, *steps):
        """Until it is at one of `steps`, or has ended."""
        until = time.monotonic() + 20
        while (s := main._install_state())["step"] not in (*steps, "done", "failed", "idle"):
            self.assertLess(time.monotonic(), until, s)
            time.sleep(0.005)
        return s

    def left(self):
        return sorted(os.listdir(self.folder)) if os.path.isdir(self.folder) else []

    def test_it_is_downloaded_checked_and_installs_itself(self):
        self.assertFalse(main._installed())
        self.assertEqual(main._install_state(), main.NOTHING)
        s = self.run_it()
        self.assertEqual((s["step"], s["version"], s["done"], s["total"]), ("done", self.VERSION, len(self.PROGRAM), len(self.PROGRAM)), s)
        self.assertEqual(self.server.asked, [("/latest/download/latest.json", None), (self.FILE, None)])
        with open(os.path.join(self.home, "told"), encoding="utf-8") as f:
            args, program = f.read().splitlines()
        self.assertEqual((args, os.path.basename(program)), ("--install --lang zh-CN", self.NAME))
        # As the user's own program: their session, and none of Decky's libraries.
        with open(os.path.join(self.home, "env"), encoding="utf-8") as f:
            env = dict(line.split("=", 1) for line in f.read().splitlines() if "=" in line)
        self.assertNotIn("LD_LIBRARY_PATH", env)
        self.assertEqual((env["HOME"], env["XDG_RUNTIME_DIR"]), (self.home, f"/run/user/{os.getuid()}"))
        self.assertTrue(main._installed())
        self.assertNotIn(self.NAME, self.left(), "the download isn't kept")

    @unittest.skipUnless(shutil.which("node"), "the release's scripts need Node")
    def test_the_list_as_a_release_writes_it(self):
        folder = os.path.join(self.home, "release")
        os.mkdir(folder)
        list_file = os.path.join(folder, "latest.json")
        windows = {"signature": "w", "url": "https://example.com/setup.exe"}
        files = {list_file: json.dumps({"version": self.VERSION, "notes": "### 中文", "platforms": {"windows-x86_64": windows}})}
        names = {f"Ludonimbus-{self.VERSION}-{machine}.AppImage": f"{machine}'s" for machine in main.ENTRIES}
        older = f"Ludonimbus-{self.VERSION}-aarch64.in-app-update"
        for name, signature in {**names, older: "older"}.items():
            files |= {os.path.join(folder, name): "", os.path.join(folder, f"{name}.sig"): f"{signature}\n"}
        for path, text in files.items():
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
        script = os.path.join(HERE, "..", "scripts", "updater-linux.mjs")
        downloads = [path for path in files if path.endswith((".AppImage", ".in-app-update"))]
        subprocess.run(["node", script, list_file, "https://example.com/v9", *downloads], check=True, stdout=subprocess.DEVNULL)
        with open(list_file, encoding="utf-8") as f:
            entries = json.load(f)["platforms"]
        self.assertEqual(entries.pop("windows-x86_64"), windows)
        # Versions older than 1.2.0 look here, and can't put an AppImage in place in DroidDeck.
        self.assertEqual(entries.pop("linux-aarch64"), {"signature": "older", "url": f"https://example.com/v9/{older}"})
        for machine, entry in main.ENTRIES.items():
            url = f"https://example.com/v9/Ludonimbus-{self.VERSION}-{machine}.AppImage"
            self.assertEqual(entries.pop(entry), {"signature": f"{machine}'s", "url": url})
            web = types.SimpleNamespace(fetch=lambda _web, _url, file, *_: shutil.copy(list_file, file))
            self.assertEqual(main._Install.newest(web, None, self.home, machine), (self.VERSION, f"{machine}'s"))
        self.assertEqual(entries, {})

    def test_a_download_goes_on_where_the_connection_broke(self):
        size = len(self.PROGRAM)
        self.server.cuts = [None, 3000, 5000]
        self.assertEqual(self.run_it()["step"], "done")
        self.assertEqual([r for p, r in self.server.asked if p == self.FILE], [None, "bytes=3000-", "bytes=8000-"])
        self.assertEqual(main._install_state()["done"], size)

    def test_given_up_and_tried_again_it_goes_on_too(self):
        # Part of it, then nothing at all until it gives up.
        self.server.cuts = [None, 3000, 0, 0, 0]
        s = self.run_it()
        self.assertEqual((s["step"], s["error"]), ("failed", "offline"), s)
        self.assertEqual(os.path.getsize(os.path.join(self.folder, self.NAME)), 3000)
        self.server.asked.clear()
        self.assertEqual(self.run_it()["step"], "done")
        self.assertEqual(self.server.asked[-1], (self.FILE, "bytes=3000-"))
        # What an older release's download left is not gone on with.
        self.release(self.PROGRAM, "9.2.0")
        with open(os.path.join(self.folder, self.NAME), "wb") as f:
            f.write(b"old")
        self.assertEqual(self.run_it()["version"], "9.2.0")
        self.assertNotIn(self.NAME, self.left())

    def test_a_file_that_isnt_the_release_never_runs(self):
        for program, signature in [
            (self.PROGRAM + b"x", release_signature(self.PROGRAM, self.NAME)),
            (self.PROGRAM, release_signature(self.PROGRAM, self.NAME, secret=bytes(32))),
            (self.PROGRAM, release_signature(self.PROGRAM, f"Ludonimbus-1.2.0-{self.MACHINE}.AppImage")),
        ]:
            self.release(program, signature=signature)
            s = self.run_it()
            self.assertEqual((s["step"], s["error"]), ("failed", "signature"), s)
            self.assertFalse(os.path.exists(os.path.join(self.home, "told")))
            self.assertNotIn(self.NAME, self.left(), "and isn't kept")

    def test_what_cannot_be_installed_is_said(self):
        # A release from before `--install`, or one older than this plugin.
        for plugin, release in [("", "1.1.1"), ("1.2.0-rc.51", "1.1.1"), ("1.10.0", "1.9.3")]:
            decky.DECKY_PLUGIN_VERSION = plugin
            self.release(self.PROGRAM, release)
            s = self.run_it()
            self.assertEqual((s["error"], s["detail"]), ("old", f"v{release}"), plugin)
        # Nor does it matter what that has for this processor: ARM's entry had another name.
        self.server.files["/latest/download/latest.json"] = b'{"version": "1.1.1", "platforms": {}}'
        self.assertEqual(self.run_it()["error"], "old")
        # One without this processor's file.
        for broken in [b"<html>", b"[]", b'{"version": "9.1.0", "platforms": {}}', b'{"version": "../../x", "platforms": {}}']:
            self.server.files["/latest/download/latest.json"] = broken
            self.assertEqual(self.run_it()["error"], "noBuild", broken)
        # GitHub says no.
        self.server.files.clear()
        s = self.run_it()
        self.assertEqual((s["error"], s["detail"]), ("github", "HTTP 404 Not Found"))
        # Sent on to a server without HTTPS.
        self.server.redirect["/latest/download/latest.json"] = f"{self.server.url}/elsewhere"
        s = self.run_it()
        self.assertEqual(s["error"], "github")
        self.assertIn("redirect to http://", s["detail"])
        # Not reached at all.
        with mock.patch.object(main, "RELEASES", "http://127.0.0.1:9"):
            self.assertEqual(self.run_it()["error"], "offline")

    def test_a_full_disk_is_said_before_downloading(self):
        full = types.SimpleNamespace(free=1000)
        with mock.patch.object(main.shutil, "disk_usage", lambda _: full):
            s = self.run_it()
        self.assertEqual((s["step"], s["error"]), ("failed", "space"), s)
        self.assertEqual(os.path.getsize(os.path.join(self.folder, self.NAME)), 0)

    def test_what_the_installer_says_last_is_why(self):
        program = b"#!/bin/sh\necho first\necho 'no room' >&2\necho\nexit 3\n"
        self.release(program)
        s = self.run_it()
        self.assertEqual((s["step"], s["error"], s["detail"]), ("failed", "install", "no room"))
        # It was all downloaded: trying again doesn't do that a second time.
        self.server.asked.clear()
        self.assertEqual(self.run_it()["detail"], "no room")
        self.assertEqual(self.server.asked[-1], (self.FILE, f"bytes={len(program)}-"))
        # One that says nothing, and one that never ends.
        for version, program, secs, why in [("9.2.0", b"#!/bin/sh\nexit 4\n", 60, "exit 4"), ("9.3.0", b"#!/bin/sh\nsleep 60\n", 0.2, "0.2 s")]:
            self.release(program, version)
            with mock.patch.object(main, "INSTALL_SECS", secs):
                s = self.run_it()
            self.assertEqual((s["error"], s["detail"]), ("install", why))
        # Installed, but the service doesn't answer.
        self.release(self.PROGRAM, "9.4.0")
        self.started = {"ok": False, "error": "noAnswer", "detail": "inactive"}
        s = self.run_it()
        self.assertEqual((s["error"], s["detail"]), ("start", "inactive"))

    def test_cancelling_stops_it_and_deletes_what_there_was(self):
        self.server.hold = threading.Event()
        main._start_install("en")
        first = main._installing
        until = time.monotonic() + 10
        while not main._install_state().get("done"):
            self.assertLess(time.monotonic(), until)
            time.sleep(0.005)
        # A second press changes nothing: there is one at a time.
        self.assertEqual(main._start_install("en")["step"], "download")
        self.assertIs(main._installing, first)
        self.assertEqual(main._cancel_install(), main.NOTHING)
        # Started again while the connection of the first is still open: it waits for that to end.
        main._start_install("en")
        self.assertEqual(main._install_state()["step"], "download")
        self.server.hold.set()
        s = self.wait()
        self.assertEqual((s["step"], s["done"]), ("done", len(self.PROGRAM)), s)
        first.thread.join(10)
        self.assertEqual([r for p, r in self.server.asked if p == self.FILE], [None, None], "the first one's part was deleted")

    def test_once_it_installs_itself_it_is_too_late_to_cancel(self):
        self.release(b'#!/bin/sh\nwhile [ ! -e "$HOME/go" ]; do sleep 0.01; done\n')
        main._start_install("en")
        self.assertEqual(self.wait("install")["step"], "install")
        self.assertEqual(main._cancel_install()["step"], "install")
        open(os.path.join(self.home, "go"), "w").close()
        self.assertEqual(self.wait()["step"], "done")
        # What ended is put away.
        self.assertEqual(main._cancel_install(), main.NOTHING)

    def droiddeck(self, answer=None, takes=True):
        """DroidDeck, as its SessionService and AppImageManager do it: it takes
        the requests out of its folder, unpacks the file into its own list
        and says where (or `answer`). What it was asked."""
        requests = os.path.join(self.home, "session")
        os.makedirs(requests)
        os.environ["DD_LAUNCH_DIR"] = requests
        open(main.DROIDDECK_RUN, "w").close()
        self.assertTrue(main._droiddeck())
        asked = []
        ended = threading.Event()

        def watch():
            while not ended.wait(0.005):
                for name in os.listdir(requests):
                    key = re.fullmatch(r"desktop-import-([0-9a-f]{16})\.request", name)
                    if not key or not takes:
                        continue
                    with open(os.path.join(requests, name), encoding="utf-8") as f:
                        fields = dict(line.split("=", 1) for line in f.read().splitlines())
                    os.remove(os.path.join(requests, name))
                    asked.append({**fields, "named": key.group(1)})
                    said = answer
                    if said is None:
                        id = re.sub("[^a-z0-9]+", "-", os.path.basename(fields["path"]).removesuffix(".AppImage").lower())
                        folder = os.path.join(main.DROIDDECK_APPS, id)
                        os.makedirs(os.path.join(folder, "app"))
                        shutil.copy(fields["path"], os.path.join(folder, "app", "AppRun"))
                        os.chmod(os.path.join(folder, "app", "AppRun"), 0o755)
                        said = f"ok {folder}"
                    partial = os.path.join(requests, f"desktop-import-{fields['id']}.result.tmp")
                    with open(partial, "w", encoding="utf-8") as f:
                        f.write(said + "\n")
                    os.replace(partial, partial.removesuffix(".tmp"))

        thread = threading.Thread(target=watch, daemon=True)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(ended.set)
        return asked, requests

    def test_in_droiddeck_it_is_imported_there(self):
        asked, requests = self.droiddeck()
        self.assertFalse(main._installed())
        self.release(self.PROGRAM, machine="aarch64")
        s = self.run_it()
        self.assertEqual((s["step"], s["version"], s["done"]), ("done", self.VERSION, len(self.PROGRAM)), s)
        name = f"Ludonimbus-{self.VERSION}-aarch64.AppImage"
        self.assertEqual(len(asked), 1)
        self.assertEqual((asked[0]["id"], asked[0]["kind"], asked[0]["path"]), (asked[0]["named"], "appimage", os.path.realpath(os.path.join(self.folder, name))))
        self.assertFalse(os.path.exists(os.path.join(self.home, "told")), "it isn't told to install itself")
        self.assertTrue(main._installed())
        folder = os.path.join(main.DROIDDECK_APPS, "ludonimbus-9-1-0-aarch64")
        self.assertEqual(main._imported(), os.path.join(folder, "app", "AppRun"))
        # As DroidDeck notes a release it downloaded itself: its list can update it.
        notes = {}
        for note in ("github-repo", "github-tag", "github-asset"):
            with open(os.path.join(folder, note), encoding="utf-8") as f:
                notes[note] = f.read()
        self.assertEqual(notes, {"github-repo": "Shupian0510/Ludonimbus", "github-tag": "v9.1.0", "github-asset": name})
        self.assertEqual((self.left(), os.listdir(requests)), ([], []), "nothing is left behind")

    def test_why_droiddeck_did_not_import_it(self):
        self.droiddeck(answer="error Not enough free space to import it")
        self.release(self.PROGRAM, machine="aarch64")
        s = self.run_it()
        self.assertEqual((s["step"], s["error"], s["detail"]), ("failed", "install", "Not enough free space to import it"), s)
        self.assertEqual(self.left(), [f"Ludonimbus-{self.VERSION}-aarch64.AppImage"], "kept for the next try")

    def test_an_import_that_is_not_there_is_none(self):
        self.droiddeck(answer="ok /opt/appimages/user/gone")
        self.release(self.PROGRAM, machine="aarch64")
        self.assertEqual(self.run_it()["error"], "install")

    def test_a_droiddeck_that_does_not_answer(self):
        _, requests = self.droiddeck(takes=False)
        self.release(self.PROGRAM, machine="aarch64")
        with mock.patch.object(main, "TAKEN_SECS", 0.1):
            self.assertEqual(self.run_it()["error"], "droiddeck")
        self.assertEqual(os.listdir(requests), [], "it isn't imported after all, later")
        # A session without the folder for requests: the panel says how to do it in DroidDeck.
        about = asyncio.run(main.Plugin().about())
        self.assertEqual((about["droiddeck"], about["installs"]), (True, True))
        os.environ["DD_LAUNCH_DIR"] = ""
        about = asyncio.run(main.Plugin().about())
        self.assertEqual((about["droiddeck"], about["installs"]), (True, False))
        self.assertEqual(self.run_it()["error"], "droiddeck")

    def test_droiddeck_needs_more_space(self):
        self.droiddeck()
        self.release(self.PROGRAM, machine="aarch64")
        room = types.SimpleNamespace(free=4 * len(self.PROGRAM) - 1)
        with mock.patch.object(main.shutil, "disk_usage", lambda _: room):
            self.assertEqual(self.run_it()["error"], "space")
            room.free += 1
            self.assertEqual(self.run_it()["step"], "done")


class WhatIsHere(unittest.TestCase):
    def setUp(self):
        self.home = tempfile.mkdtemp(prefix="ludo-decky-")
        self.addCleanup(shutil.rmtree, self.home, ignore_errors=True)
        decky.DECKY_USER_HOME = self.home
        decky.DECKY_PLUGIN_LOG_DIR = self.home
        self.apps = os.path.join(self.home, "opt", "appimages", "user")
        for patch in [
            mock.patch.dict(os.environ, {"FEX_APP_CONFIG_LOCATION": "", "DD_LAUNCH_DIR": ""}),
            mock.patch.object(main, "DROIDDECK_APPS", self.apps),
            mock.patch.object(main, "DROIDDECK_RUN", os.path.join(self.home, "droiddeck-appimage-run")),
            mock.patch.object(main, "_systemd", lambda: False),
        ]:
            patch.start()
            self.addCleanup(patch.stop)
        os.environ.pop("XDG_CONFIG_HOME", None)
        main._own = None
        self.addCleanup(main._stop_agent)

    def put(self, *path, text=""):
        file = os.path.join(self.home, *path)
        os.makedirs(os.path.dirname(file), exist_ok=True)
        with open(file, "w", encoding="utf-8") as f:
            f.write(text)
        return file

    def program(self, *path, text="#!/bin/sh\n"):
        file = self.put(*path, text=text)
        os.chmod(file, 0o755)
        return file

    def imported(self, id, arch="arm64", text="#!/bin/sh\n", age=0):
        """An AppImage as DroidDeck has it in its list, built `age` seconds ago."""
        self.put("opt", "appimages", "user", id, "arch", text=arch)
        app = self.program("opt", "appimages", "user", id, "app", "AppRun", text=text)
        os.utime(app, (time.time() - age,) * 2)
        return app

    def test_installed_means_something_to_start(self):
        bin = (".config", "Ludonimbus", "bin")
        self.assertFalse(main._installed())
        os.makedirs(os.path.join(self.home, ".local", "share", "flatpak", "app", main.FLATPAK))
        self.assertTrue(main._installed(), "the Flatpak")
        shutil.rmtree(os.path.join(self.home, ".local"))
        # The background service install-linux.sh set up, or the opener.
        unit = self.put(".config", "systemd", "user", main.SERVICE)
        self.assertTrue(main._installed())
        os.remove(unit)
        self.put(*bin, "ludonimbus-open")
        self.assertTrue(main._installed())
        app = os.path.join(self.home, ".local", "share", "ludonimbus", "Ludonimbus.AppImage")
        note = self.put(*bin, "app-path", text=app + "\n")
        self.assertFalse(main._installed(), "the AppImage was deleted by hand")
        self.program(".local", "share", "ludonimbus", "Ludonimbus.AppImage")
        self.assertTrue(main._installed())

    def test_an_import_deleted_in_droiddeck_is_gone(self):
        first = self.imported("ludonimbus-1-1-1-aarch64", age=100)
        self.assertTrue(main._installed(), "imported, never opened")
        self.put(".config", "Ludonimbus", "bin", "ludonimbus-open")
        self.put(".config", "Ludonimbus", "bin", "app-path", text=first)
        self.assertTrue(main._installed())
        # Deleted in DroidDeck's list: what Ludonimbus kept in the home folder stays.
        shutil.rmtree(os.path.dirname(os.path.dirname(first)))
        self.assertFalse(main._installed())
        self.assertEqual(main._start()["error"], "notInstalled", "and nothing is started")
        self.imported("something-else")
        self.assertFalse(main._installed())
        # Another version in its place: the newest.
        second = self.imported("ludonimbus-1-2-0-aarch64", age=10)
        self.imported("ludonimbus", age=50)
        self.assertTrue(main._installed())
        self.assertEqual(main._imported(), second)

    def test_what_runs_the_background_service(self):
        args = ["--agent", "--parent", str(os.getpid())]
        self.assertIsNone(main._agent_command())
        arm = self.imported("ludonimbus-1-2-0-aarch64", age=10)
        self.assertEqual(main._agent_command(), [arm, *args], "imported, never opened")
        opener = self.put(".config", "Ludonimbus", "bin", "ludonimbus-open")
        note = self.put(".config", "Ludonimbus", "bin", "app-path", text=arm)
        self.assertEqual(main._agent_command(), ["/bin/sh", opener, *args])
        # An opener that is there, but the program it knows isn't.
        self.put(".config", "Ludonimbus", "bin", "app-path", text="/opt/appimages/user/gone/app/AppRun")
        self.assertEqual(main._agent_command(), [arm, *args])
        os.remove(note)
        self.assertEqual(main._agent_command(), [arm, *args])
        # One for x86 runs emulated: DroidDeck starts it.
        x86 = self.imported("ludonimbus-1-2-0-x86-64", arch="x86_64")
        run = self.program("droiddeck-appimage-run")
        self.assertEqual(main._agent_command(), [run, os.path.dirname(os.path.dirname(x86)), *args])

    def test_an_import_that_was_never_opened_is_started(self):
        # It answers as the background service does, once it has written down where.
        agent = self.put(
            "agent.py",
            text=(
                "import http.server, json, os, sys\n"
                "class H(http.server.BaseHTTPRequestHandler):\n"
                "    def do_GET(self):\n"
                "        ok = self.headers['Authorization'] == 'Bearer t'\n"
                "        self.send_response(200 if ok else 401)\n"
                "        self.end_headers()\n"
                "        self.wfile.write(json.dumps(sys.argv[1:]).encode())\n"
                "    def log_message(self, *_): pass\n"
                "s = http.server.HTTPServer(('127.0.0.1', 0), H)\n"
                "d = os.path.expanduser('~/.config/Ludonimbus')\n"
                "os.makedirs(d, exist_ok=True)\n"
                "open(d + '/new', 'w').write(json.dumps({'port': s.server_address[1], 'token': 't'}))\n"
                "os.replace(d + '/new', d + '/agent.json')\n"
                "s.serve_forever()\n"
            ),
        )
        self.imported("ludonimbus-1-2-0-aarch64", text=f'#!/bin/sh\nexec "{sys.executable}" "{agent}" "$@"\n')
        self.assertEqual(main._start(), {"ok": True, "already": False})
        self.assertEqual(main._call("GET", "/v1/ping")["body"], ["--agent", "--parent", str(os.getpid())])
        self.assertEqual(main._start(), {"ok": True, "already": True})

    def test_droiddeck_installs_appimages_itself(self):
        self.assertFalse(main._droiddeck())
        os.environ["FEX_APP_CONFIG_LOCATION"] = "/data/data/app.droiddeck/files/droiddeck-fex/config"
        self.assertTrue(main._droiddeck())


if __name__ == "__main__":
    unittest.main()
