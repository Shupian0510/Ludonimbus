"""Ludonimbus for Decky Loader: the backend forwards requests to Ludonimbus's
local API (the desktop app's or the headless `ludonimbus-agent`, whichever
wrote `agent.json`), adding its token. Both serve the same API
(crates/core/src/localapi); the endpoints are in docs/steam-plugin.md.

In Game Mode the desktop app doesn't run, so when nothing answers the panel
offers to start the background service (`systemctl --user start
ludonimbus-agent.service`). Where it isn't set up, and where there is no
systemd at all (DroidDeck), the plugin runs the service itself, with the
opener Ludonimbus keeps beside its launch wrapper
(`~/.config/Ludonimbus/bin/ludonimbus-open --agent`): without systemd as
soon as the plugin is loaded. It stops when the plugin does.

This plugin is only the panel: Ludonimbus itself syncs the saves. Where it
isn't installed (the plugin came from a plugin store or a ZIP, or the app was
deleted), the panel offers to: the newest release from GitHub, its signature
checked as in-app updates check it, installs itself, or in DroidDeck is
imported by it ([`_Install`])."""

import asyncio
import base64
import glob
import hashlib
import http.client
import json
import os
import pwd
import re
import shutil
import signal
import ssl
import subprocess
import threading
import time
import urllib.error
import urllib.request

import decky

SERVICE = "ludonimbus-agent.service"
FLATPAK = "io.github.shupian0510.ludonimbus"
# DroidDeck (Android): where it unpacks the AppImages it imports, a folder
# each, and what starts one with its settings for graphics and emulation.
DROIDDECK_APPS = "/opt/appimages/user"
DROIDDECK_RUN = "/usr/local/bin/droiddeck-appimage-run"
# How long a freshly started service has to answer; and the first time, when
# it puts the launch wrapper and Ludusavi in place before.
START_WAIT_SECS = 15
FIRST_START_SECS = 60
# How long until the plugin runs a service that stopped again.
RETRY_SECS = 30
# `GET /v1/changes` waits up to 25 s for something to change (API 6).
CHANGES_TIMEOUT = 40
# Adding a game may read Ludusavi's database for the first time (API 11);
# backing one up while it runs waits for a moment it isn't saving (API 12).
LONG_TIMEOUT = 120
TIMEOUT = 20


def _home() -> str:
    return getattr(decky, "DECKY_USER_HOME", None) or os.path.expanduser("~")


def _user() -> str:
    return getattr(decky, "DECKY_USER", None) or os.environ.get("USER") or os.path.basename(_home())


def _config() -> str:
    return os.environ.get("XDG_CONFIG_HOME") or os.path.join(_home(), ".config")


def _agent_file() -> str:
    return os.path.join(_config(), "Ludonimbus", "agent.json")


def _opener() -> str:
    return os.path.join(_config(), "Ludonimbus", "bin", "ludonimbus-open")


def _agent():
    with open(_agent_file(), "r", encoding="utf-8") as f:
        return json.load(f)


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


# Only ever 127.0.0.1: no system proxy (it would see the token) and no
# redirects (they would carry it elsewhere).
_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}), _NoRedirect())


def _call(method: str, path: str):
    """The blocking part of `Plugin.request`, run in a worker thread."""
    try:
        info = _agent()
    except (OSError, ValueError):
        return {"ok": False, "status": 0, "body": {"error": "Ludonimbus is not running"}}
    req = urllib.request.Request(
        f"http://127.0.0.1:{int(info['port'])}{path}",
        method=method,
        data=b"" if method == "POST" else None,
        headers={"Authorization": f"Bearer {info['token']}"},
    )
    long = path.split("?")[0].endswith(("/add", "/steam-sync", "/checkpoint"))
    timeout = CHANGES_TIMEOUT if path.startswith("/v1/changes") else LONG_TIMEOUT if long else TIMEOUT
    try:
        with _OPENER.open(req, timeout=timeout) as resp:
            return {"ok": True, "status": resp.status, "body": json.loads(resp.read() or b"null")}
    except urllib.error.HTTPError as e:
        try:
            body = json.loads(e.read() or b"null")
        except ValueError:
            body = {"error": str(e)}
        return {"ok": False, "status": e.code, "body": body}
    except (urllib.error.URLError, OSError, ValueError, KeyError, TypeError) as e:
        return {"ok": False, "status": 0, "body": {"error": str(e)}}


def _as_user():
    """To run a program as the Deck's user: its environment, and for
    `subprocess` whom to run it as, where this backend is root."""
    env = dict(os.environ)
    # Decky's own Python libraries (PyInstaller's), which other programs must not load.
    env.pop("LD_LIBRARY_PATH", None)
    if env.get("LD_LIBRARY_PATH_ORIG"):
        env["LD_LIBRARY_PATH"] = env["LD_LIBRARY_PATH_ORIG"]
    env["HOME"] = _home()
    who = {}
    if os.geteuid() == 0 and _user() != "root":
        try:
            u = pwd.getpwnam(_user())
            who = {"user": u.pw_uid, "group": u.pw_gid, "extra_groups": []}
            env["USER"] = env["LOGNAME"] = u.pw_name
        except KeyError:
            pass
    return env, who


def _in_session(env: dict, uid: int) -> dict:
    """Decky starts plugin backends without the user's session: with the
    user's runtime folder and session bus, for what talks to systemd."""
    run = f"/run/user/{uid}"
    env["XDG_RUNTIME_DIR"] = run
    env["DBUS_SESSION_BUS_ADDRESS"] = f"unix:path={run}/bus"
    return env


def _systemctl(*args: str):
    """`systemctl --user …` for the Deck's user: (exit code, what it said).
    A backend running as root reaches the user's manager with `--machine`."""
    env, _ = _as_user()
    cmd = ["systemctl", "--user"]
    if os.geteuid() == 0:
        cmd.append(f"--machine={_user()}@")
    else:
        _in_session(env, os.getuid())
    try:
        p = subprocess.run(cmd + list(args), env=env, capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.SubprocessError) as e:
        return 1, str(e)
    said = (p.stderr or p.stdout or "").strip().splitlines()
    return p.returncode, said[-1] if said else ""


def _service_installed() -> bool:
    return os.path.isfile(os.path.join(_config(), "systemd", "user", SERVICE))


def _systemd() -> bool:
    return os.path.isdir("/run/systemd/system")


def _noted():
    """Where Ludonimbus was when it last ran, as it noted beside its opener;
    `None`: no note."""
    try:
        with open(os.path.join(os.path.dirname(_opener()), "app-path"), "r", encoding="utf-8") as f:
            return f.read().strip()
    except (OSError, ValueError):
        return None


def _imported() -> str:
    """DroidDeck's import of Ludonimbus, the newest there is: the program in
    it; "" for none. The opener looks the same way (core::paths)."""
    newest, when = "", 0.0
    for app in glob.glob(os.path.join(DROIDDECK_APPS, "ludonimbus*", "app", "AppRun")):
        try:
            made = os.stat(app).st_mtime
        except OSError:
            continue
        if os.access(app, os.X_OK) and (not newest or made > when):
            newest, when = app, made
    return newest


def _installed() -> bool:
    """Ludonimbus is on this device: the Flatpak; DroidDeck's import of it; or
    its background service or its opener, and the program those start: they
    stay when it is deleted."""
    if any(os.path.isdir(os.path.join(d, "app", FLATPAK)) for d in (os.path.join(_home(), ".local", "share", "flatpak"), "/var/lib/flatpak")):
        return True
    if _imported():
        return True
    if not (_service_installed() or os.path.isfile(_opener())):
        return False
    app = _noted()
    return app is None or os.access(app, os.X_OK)


def _droiddeck() -> bool:
    """DroidDeck (Android) keeps the AppImages it imports itself and starts
    them from its own list: Ludonimbus doesn't install itself there."""
    if os.path.exists(DROIDDECK_RUN) or "droiddeck-fex" in os.environ.get("FEX_APP_CONFIG_LOCATION", ""):
        return True
    try:
        with open("/proc/version", "r", encoding="utf-8", errors="replace") as f:
            return os.uname().machine == "aarch64" and "android" in f.read().lower()
    except OSError:
        return False


def _requests() -> str:
    """Where DroidDeck takes requests from the programs in its session; ""
    where it doesn't: not DroidDeck, or a session without that folder."""
    folder = os.environ.get("DD_LAUNCH_DIR", "")
    return folder if folder and os.path.isdir(folder) and _droiddeck() else ""


def _log_file() -> str:
    return os.path.join(getattr(decky, "DECKY_PLUGIN_LOG_DIR", None) or _home(), "background-service.log")


def _said() -> str:
    """The last line the background service wrote before it stopped."""
    try:
        with open(_log_file(), "r", encoding="utf-8", errors="replace") as f:
            lines = [line.strip() for line in f.readlines()[-20:] if line.strip()]
        return lines[-1][:200] if lines else ""
    except OSError:
        return ""


# The background service this plugin runs itself, and when it last tried to.
_own = None
_tried = 0.0
_lock = threading.Lock()


def _agent_command():
    """What runs the background service: the opener Ludonimbus keeps; or, where
    the program that one knows is gone or never ran, DroidDeck's import of it,
    started as the opener does. `None`: nothing here does."""
    args = ["--agent", "--parent", str(os.getpid())]
    app = _imported()
    if os.path.isfile(_opener()) and (not app or os.access(_noted() or "", os.X_OK)):
        # The shell opens the script: nothing depends on how it may be executed.
        return ["/bin/sh", _opener(), *args]
    if not app:
        return None
    folder = os.path.dirname(os.path.dirname(app))
    try:
        with open(os.path.join(folder, "arch"), "r", encoding="utf-8") as f:
            native = f.read().strip() == "arm64"
    except (OSError, ValueError):
        native = False
    return [app, *args] if native or not os.access(DROIDDECK_RUN, os.X_OK) else [DROIDDECK_RUN, folder, *args]


def _run_agent(cmd: list):
    """Run the background service: None, or why it couldn't be started."""
    global _own
    if _own is not None and _own.poll() is None:
        return None
    env, who = _as_user()
    try:
        out = open(_log_file(), "ab")
    except OSError:
        out = open(os.devnull, "ab")
    why = None
    with out:
        # Plainly, then without a session of its own.
        for more in ({"start_new_session": True}, {}):
            try:
                _own = subprocess.Popen(cmd, env=env, cwd="/", stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT, **more, **who)
                decky.logger.info("running the background service (pid %s): %s", _own.pid, cmd)
                return None
            except (OSError, ValueError, subprocess.SubprocessError) as e:
                why = f"{type(e).__name__}: {e}"
                decky.logger.error("could not run %s (%s): %s", cmd, more, why)
    return why


def _stop_agent():
    global _own
    if _own is not None and _own.poll() is None:
        _own.terminate()
    _own = None


def _answers() -> bool:
    return _call("GET", "/v1/ping").get("ok", False)


def _start(wait: int = START_WAIT_SECS):
    """The blocking part of `Plugin.start_service`, one at a time (the plugin
    starts the service when it is loaded, the panel's button may too)."""
    with _lock:
        return _start_now(wait)


def _start_again():
    """Where only the plugin runs the service and nothing answers: it stopped,
    or Ludonimbus has been imported since."""
    if not _lock.locked() and time.monotonic() - _tried > RETRY_SECS and _installed():
        _start()


def _start_now(wait: int):
    global _tried
    if _answers():
        return {"ok": True, "already": True}
    unit = _service_installed() and _systemd()
    cmd = None if unit else _agent_command()
    # What would start it may still be there when the app has been deleted.
    if not _installed() or not (unit or cmd):
        decky.logger.error("no Ludonimbus to start (systemd: %s, opener there: %s, the app was at %s)", _systemd(), os.path.isfile(_opener()), _noted())
        return {"ok": False, "error": "notInstalled", "detail": _noted() or _opener()}
    _tried = time.monotonic()
    if unit:
        code, said = _systemctl("start", SERVICE)
    else:
        said = _run_agent(cmd)
        code = 0 if said is None else 1
    if code != 0:
        decky.logger.error("the background service: %s", said)
        return {"ok": False, "error": "failed", "detail": said}
    for _ in range(wait * 2):
        if _answers():
            return {"ok": True, "already": False}
        if not unit and _own is not None and _own.poll() is not None:
            break
        time.sleep(0.5)
    if unit:
        _, state = _systemctl("is-active", SERVICE)
    else:
        code = _own.poll() if _own is not None else None
        state = "running" if code is None else f"exit {code}: {_said()}"
    decky.logger.error("the background service started but doesn't answer (%s)", state)
    return {"ok": False, "error": "noAnswer", "detail": state}


# --- Installing Ludonimbus ------------------------------------------------

# Ludonimbus's releases. The newest one's `latest.json` is what in-app
# updates read: its version, and the signature of each system's file.
REPOSITORY = "Shupian0510/Ludonimbus"
RELEASES = f"https://github.com/{REPOSITORY}/releases"
# Each processor's entry in `latest.json`. ARM has had this one since 1.2.0: under
# `linux-aarch64`, older versions are told to update by hand (scripts/updater-linux.mjs).
ENTRIES = {"x86_64": "linux-x86_64", "aarch64": "linux-aarch64-v2"}
# The public half of the key every release is signed with, as in-app updates
# know it (`plugins.updater.pubkey` in app/src-tauri/tauri.conf.json; test_main.py compares).
KEY = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDk5NUY4Qjk5OUJGNkZDQjgKUldTNC9QYWJtWXRmbVRpWjlFOU9OcTNNUy9YWEVLK2UrOWxvT2RoUEVabmlQVHhISmRTa0ZxMS8K"
# The first version that installs itself when told to (`--install`). Nor is one
# installed that is older than this plugin: the settings here may be a newer one's.
FIRST = (1, 2, 0)
# A connection that stands still this long is made again, going on where it stopped;
# after these pauses without a single byte more, it is given up: sooner
# before the download, when the user is looking at whether it begins.
STALLED_SECS = 15
PAUSES = (2, 4, 8, 15)
FIRST_PAUSES = (1,)
# The most `latest.json` and the AppImage (about 110 MB) may be.
MOST_JSON = 1 << 20
MOST = 600 << 20
# Beside the AppImage, downloaded and then installed: the launch wrapper and Ludusavi.
SPARE = 150 << 20
# How long the AppImage has to install itself and start the service.
INSTALL_SECS = 180
# How long DroidDeck has to take up the request to import it, and to have done
# so: it copies and unpacks the AppImage, on an SD card too. The space that
# takes besides the download, in AppImages.
TAKEN_SECS = 20
IMPORT_SECS = 900
IMPORT_SPACE = 3
# How far installing is (`install_state`): not begun.
NOTHING = {"step": "idle", "version": "", "done": 0, "total": 0, "error": "", "detail": ""}


class _Stopped(Exception):
    """The user cancelled, or the plugin goes."""


class _Failed(Exception):
    """Why Ludonimbus wasn't installed: `error` for the panel's words, `detail` in those of what failed."""

    def __init__(self, error: str, detail: str = ""):
        super().__init__(f"{error}: {detail}")
        self.error = error
        self.detail = detail


# Ed25519 (RFC 8032), only to check signatures: Decky's Python has none of it.
# Points are (X, Y, Z, T) with x = X/Z, y = Y/Z, xy = T/Z.
_P = 2**255 - 19
_ORDER = 2**252 + 27742317777372353535851937790883648493
_D = -121665 * pow(121666, -1, _P) % _P


def _point(raw: bytes):
    """The point these 32 bytes stand for; `None` for none."""
    y = int.from_bytes(raw, "little")
    odd, y = y >> 255, y & ((1 << 255) - 1)
    if y >= _P:
        return None
    square = (y * y - 1) * pow(_D * y * y + 1, -1, _P) % _P
    x = pow(square, (_P + 3) // 8, _P)
    if (x * x - square) % _P:
        x = x * pow(2, (_P - 1) // 4, _P) % _P
    if (x * x - square) % _P or (x == 0 and odd):
        return None
    if x & 1 != odd:
        x = _P - x
    return (x, y, 1, x * y % _P)


def _add(p, q):
    a, b = (p[1] - p[0]) * (q[1] - q[0]) % _P, (p[1] + p[0]) * (q[1] + q[0]) % _P
    c, d = 2 * p[3] * q[3] * _D % _P, 2 * p[2] * q[2] % _P
    e, f, g, h = b - a, d - c, d + c, b + a
    return (e * f % _P, g * h % _P, f * g % _P, e * h % _P)


def _times(n: int, p):
    q = (0, 1, 1, 0)
    while n:
        if n & 1:
            q = _add(q, p)
        p = _add(p, p)
        n >>= 1
    return q


_BASE = _point((4 * pow(5, -1, _P) % _P).to_bytes(32, "little"))


def _signed(key: bytes, message: bytes, signature: bytes) -> bool:
    """`signature` (64 bytes) is `key`'s over `message`."""
    if len(key) != 32 or len(signature) != 64:
        return False
    a, r = _point(key), _point(signature[:32])
    s = int.from_bytes(signature[32:], "little")
    if a is None or r is None or s >= _ORDER:
        return False
    k = int.from_bytes(hashlib.sha512(signature[:32] + key + message).digest(), "little") % _ORDER
    p, q = _times(s, _BASE), _add(r, _times(k, a))
    return (p[0] * q[2] - q[0] * p[2]) % _P == 0 and (p[1] * q[2] - q[1] * p[2]) % _P == 0


def _genuine(signature: str, digest: bytes, name: str) -> bool:
    """The file with this BLAKE2b digest is the release's `name`:
    `signature` is minisign's, as `latest.json` has it (base64 of its four
    lines), over the digest; and over that signature with its comment, which
    says the file's name and so its version."""
    try:
        key = base64.b64decode(base64.b64decode(KEY).decode().splitlines()[1], validate=True)
        _, file, comment, both = base64.b64decode(signature, validate=True).decode().splitlines()[:4]
        file, both = base64.b64decode(file, validate=True), base64.b64decode(both, validate=True)
    except (ValueError, IndexError):
        return False
    said = comment.removeprefix("trusted comment: ")
    # "ED": of the digest, not the file itself; then the key's number, as in the key.
    return (
        file[:2] == b"ED"
        and file[2:10] == key[2:10]
        and _signed(key[10:], digest, file[10:])
        and _signed(key[10:], file[10:] + said.encode(), both)
        and f"file:{name}" in said.split("\t")
    )


class _HttpsOnly(urllib.request.HTTPRedirectHandler):
    """GitHub sends downloads on to its storage: there, too, only over HTTPS."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if not newurl.startswith("https://"):
            raise urllib.error.HTTPError(req.full_url, code, f"redirect to {newurl}", headers, fp)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def _web():
    """What downloads from GitHub. Decky's Python looks for certificates
    where its build machine keeps them, and finds none on a Deck: the ones
    it brings along (certifi's) and the system's."""
    tls = ssl.create_default_context()
    files = ["/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt", "/etc/ssl/ca-bundle.pem"]
    try:
        import certifi

        files.insert(0, certifi.where())
    except ImportError:
        pass
    for file in files:
        try:
            tls.load_verify_locations(cafile=file)
        except OSError:
            pass
    web = urllib.request.build_opener(urllib.request.HTTPSHandler(context=tls), _HttpsOnly())
    web.addheaders = [("User-Agent", "Ludonimbus-Decky")]
    return web


def _downloads() -> str:
    return os.path.join(getattr(decky, "DECKY_PLUGIN_RUNTIME_DIR", None) or os.path.join(_home(), ".cache", "ludonimbus"), "download")


class _Install:
    """Ludonimbus onto this device, in a thread of its own: it goes on while
    the menu is closed, and the panel asks how far it is (`install_state`).

    `download`: the newest release's AppImage for this processor, from
    GitHub; `check`: its signature; `install`: it installs itself as
    opening it on the desktop does (`--install`, core::selfinstall): into
    the home folder, with its menu entry, launch wrapper and background
    service; in DroidDeck, that imports it into its own list; `start`: until
    the service answers. Then `done`, or `failed` with `error` and
    `detail`: what the download has by then is kept for the next try."""

    def __init__(self, lang: str, before=None):
        self.lang = lang if lang in ("zh-CN", "en") else "en"
        self.droiddeck = _droiddeck()
        # The one cancelled before this, whose connection may still be closing.
        self.before = before
        self.stop = threading.Event()
        self.said = {**NOTHING, "step": "download"}
        self.thread = threading.Thread(target=self.run, name="install", daemon=True)
        self.thread.start()

    def step(self, step: str, **more):
        with _install_lock:
            if self.stop.is_set():
                raise _Stopped
            self.said = {**self.said, "step": step, **more}

    def run(self):
        if self.before is not None:
            self.before.thread.join()
            self.before = None
        try:
            self.install()
            self.step("done")
            decky.logger.info("installed Ludonimbus %s", self.said["version"])
        except _Stopped:
            shutil.rmtree(_downloads(), ignore_errors=True)
            decky.logger.info("installing Ludonimbus was cancelled")
        except Exception as e:  # whatever it is, the panel says it
            why = e if isinstance(e, _Failed) else _Failed("failed", f"{type(e).__name__}: {e}")
            decky.logger.error("Ludonimbus wasn't installed (%s): %s", self.said["step"], why)
            self.said = {**self.said, "step": "failed", "error": why.error, "detail": why.detail}

    def install(self):
        # DroidDeck's devices are ARM; Decky, and so this, may run emulated there.
        machine = "aarch64" if self.droiddeck else os.uname().machine
        if machine not in ENTRIES:
            raise _Failed("noBuild", machine)
        folder = _downloads()
        os.makedirs(folder, exist_ok=True)
        web = _web()
        version, signature = self.newest(web, folder, machine)
        name = f"Ludonimbus-{version}-{machine}.AppImage"
        file = os.path.join(folder, name)
        for other in os.listdir(folder):
            if other != name:
                os.remove(os.path.join(folder, other))
        self.step("download", version=version)
        self.fetch(web, f"{RELEASES}/download/v{version}/{name}", file, MOST, PAUSES, show=True)
        self.step("check")
        digest = hashlib.blake2b()
        with open(file, "rb") as f:
            while part := f.read(1 << 20):
                digest.update(part)
        if not _genuine(signature, digest.digest(), name):
            os.remove(file)
            raise _Failed("signature", name)
        self.step("install")
        if self.droiddeck:
            self.have_it_imported(file, version)
        else:
            self.run_appimage(file)
        os.remove(file)
        self.step("start")
        started = _start(FIRST_START_SECS)
        if not started["ok"]:
            raise _Failed("start", started.get("detail", ""))

    def newest(self, web, folder: str, machine: str):
        """The newest release: its version, and its AppImage's signature."""
        file = os.path.join(folder, "latest.json")
        try:
            os.remove(file)
        except OSError:
            pass
        self.fetch(web, f"{RELEASES}/latest/download/latest.json", file, MOST_JSON, FIRST_PAUSES)
        try:
            with open(file, "r", encoding="utf-8") as f:
                release = json.load(f)
            version = release["version"]
            numbers = tuple(int(n) for n in re.fullmatch(r"(\d+)\.(\d+)\.(\d+)", version).groups())
            own = re.match(r"(\d+)\.(\d+)\.(\d+)", getattr(decky, "DECKY_PLUGIN_VERSION", "") or "")
            if numbers < max(FIRST, tuple(int(n) for n in own.groups()) if own else FIRST):
                raise _Failed("old", f"v{version}")
            return version, release["platforms"][ENTRIES[machine]]["signature"]
        except (ValueError, KeyError, TypeError, AttributeError) as e:
            raise _Failed("noBuild", f"latest.json: {type(e).__name__} {e}") from e

    def fetch(self, web, url: str, file: str, most: int, pauses: tuple, show: bool = False):
        """`url` into `file`, going on where it stopped whenever the
        connection breaks, after `pauses`; with `show`, the panel sees how
        far it is."""
        have = os.path.getsize(file) if os.path.exists(file) else 0
        failed = 0
        with open(file, "ab") as f:
            while True:
                before = have
                try:
                    with web.open(urllib.request.Request(url, headers={"Range": f"bytes={have}-"} if have else {}), timeout=STALLED_SECS) as r:
                        if have and r.status != 206:
                            f.truncate(0)
                            have = 0
                        total = have + int(r.headers.get("Content-Length") or 0)
                        # The rest of it, and what is installed.
                        need = total - have + (IMPORT_SPACE * total if self.droiddeck else total + SPARE)
                        if show and shutil.disk_usage(os.path.dirname(file)).free < need:
                            raise _Failed("space", str(need >> 20))
                        while chunk := r.read1(1 << 18):
                            have += len(chunk)
                            if max(have, total) > most:
                                raise _Failed("noBuild", f"{max(have, total)} bytes")
                            self.step("download", **({"done": have, "total": total} if show else {}))
                            try:
                                f.write(chunk)
                                f.flush()
                            except OSError as e:
                                # The disk, not the connection.
                                raise _Failed("failed", str(e)) from e
                    if have >= total:
                        return
                    why = f"{have} / {total}"
                except urllib.error.HTTPError as e:
                    e.close()
                    why = f"HTTP {e.code} {e.msg}"
                    if e.code == 416 and have:
                        if (e.headers.get("Content-Range") or "").endswith(f"/{have}"):
                            # All of it is here: last time it was installing that failed.
                            return
                        f.truncate(0)
                        have = before = 0
                    elif e.code < 500 and e.code not in (408, 429):
                        raise _Failed("github", why) from e
                except (OSError, http.client.HTTPException) as e:
                    cause = getattr(e, "reason", None) or e
                    why = str(cause) or type(cause).__name__
                    if isinstance(cause, ssl.SSLCertVerificationError):
                        raise _Failed("offline", why) from e
                failed = 0 if have > before else failed + 1
                decky.logger.warning("downloading %s stopped at %s bytes: %s", url, have, why)
                if failed > len(pauses):
                    raise _Failed("offline", why)
                if self.stop.wait(pauses[max(failed - 1, 0)]):
                    raise _Stopped

    def run_appimage(self, file: str):
        """Run the AppImage with `--install`; what it says last is why, when it fails."""
        os.chmod(file, 0o755)
        env, who = _as_user()
        _in_session(env, who.get("user", os.getuid()))
        p = subprocess.Popen(
            [file, "--install", "--lang", self.lang],
            env=env,
            cwd="/",
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            encoding="utf-8",
            errors="replace",
            start_new_session=True,
            **who,
        )
        try:
            said, _ = p.communicate(timeout=INSTALL_SECS)
        except subprocess.TimeoutExpired:
            os.killpg(p.pid, signal.SIGKILL)
            p.wait()
            raise _Failed("install", f"{INSTALL_SECS} s") from None
        lines = [line.strip() for line in said.splitlines() if line.strip()]
        for line in lines:
            decky.logger.info("--install: %s", line)
        if p.returncode != 0:
            raise _Failed("install", lines[-1][:300] if lines else f"exit {p.returncode}")

    def have_it_imported(self, file: str, version: str):
        """DroidDeck imports the AppImage, as it does one that is opened on
        its desktop (its droiddeck-open): asked with a note in the folder
        both see, it unpacks the file and answers where to, or why not.
        Noting which release that is, as it does for the ones it downloads,
        lets DroidDeck's own list update it later."""
        requests = _requests()
        if not requests:
            raise _Failed("droiddeck")
        key = os.urandom(8).hex()
        request, answer = (os.path.join(requests, f"desktop-import-{key}.{what}") for what in ("request", "result"))
        with open(f"{request}.tmp", "w", encoding="utf-8") as f:
            f.write(f"id={key}\nkind=appimage\npath={os.path.realpath(file)}\n")
        os.replace(f"{request}.tmp", request)
        began = time.monotonic()
        while not os.path.exists(answer):
            waited = time.monotonic() - began
            # It deletes the request when it takes it up.
            if waited > IMPORT_SECS or (waited > TAKEN_SECS and os.path.exists(request)):
                try:
                    os.remove(request)
                except OSError:
                    pass
                raise _Failed("droiddeck")
            time.sleep(0.2)
        with open(answer, "r", encoding="utf-8", errors="replace") as f:
            verdict, _, said = f.read().strip().partition(" ")
        os.remove(answer)
        decky.logger.info("DroidDeck's import: %s %s", verdict, said)
        if verdict != "ok" or not os.path.exists(os.path.join(said, "app", "AppRun")):
            raise _Failed("install", said[:300])
        for note, text in (("github-repo", REPOSITORY), ("github-tag", f"v{version}"), ("github-asset", os.path.basename(file))):
            try:
                with open(os.path.join(said, note), "w", encoding="utf-8") as f:
                    f.write(text)
            except OSError as e:
                decky.logger.warning("DroidDeck's list won't update Ludonimbus: %s", e)


# The one going on, or that ended last; `None`: none, or cancelled (then that is `_cancelled`).
_installing = None
_cancelled = None
_install_lock = threading.Lock()


def _install_state() -> dict:
    run = _installing
    return dict(run.said if run is not None else NOTHING)


def _start_install(lang: str) -> dict:
    global _installing, _cancelled
    with _install_lock:
        if _installing is None or _installing.said["step"] in ("done", "failed"):
            _installing, _cancelled = _Install(lang, _cancelled), None
        return dict(_installing.said)


def _cancel_install() -> dict:
    """While it can be: once the AppImage installs itself, it goes on to the end."""
    global _installing, _cancelled
    with _install_lock:
        if _installing is not None and _installing.said["step"] not in ("install", "start"):
            _installing.stop.set()
            _installing, _cancelled = None, _installing
    return _install_state()


class Plugin:
    async def request(self, method: str, path: str):
        """Call the local API. Returns {"ok": bool, "status": int, "body": ...}."""
        if method not in ("GET", "POST") or not path.startswith("/v1/"):
            return {"ok": False, "status": 400, "body": {"error": "bad request"}}
        # Off the event loop: a slow answer must not hold up Decky.
        loop = asyncio.get_running_loop()
        r = await loop.run_in_executor(None, _call, method, path)
        if r["status"] == 0 and not _systemd():
            loop.run_in_executor(None, _start_again)
        return r

    async def about(self):
        """What the panel says when nothing answers: this plugin's version, and whether it can run the service."""
        return {
            "version": getattr(decky, "DECKY_PLUGIN_VERSION", "") or "",
            "systemd": _systemd(),
            "opener": os.path.isfile(_opener()),
            "installed": _installed(),
            "droiddeck": _droiddeck(),
            # Whether `install_app` can do it here.
            "installs": not _droiddeck() or bool(_requests()),
            "log": _log_file(),
        }

    async def start_service(self):
        """Start the background service and wait until it answers.
        Returns {"ok": bool, "error": "notInstalled" | "failed" | "noAnswer", "detail": str}."""
        return await asyncio.get_running_loop().run_in_executor(None, _start)

    async def install_app(self, lang: str):
        """Download and install Ludonimbus (`_Install`), in the language the
        panel is in ("zh-CN" or "en"); at once, with how far it is."""
        return _start_install(lang)

    async def install_state(self):
        """Returns {"step": "idle" | "download" | "check" | "install" | "start" | "done" | "failed",
        "version": str, "done": int, "total": int, "error": str, "detail": str}."""
        return _install_state()

    async def cancel_install(self):
        return _cancel_install()

    async def _main(self):
        decky.logger.info(
            "Ludonimbus plugin %s loaded; agent file: %s, systemd: %s, installed: %s, DroidDeck: %s",
            getattr(decky, "DECKY_PLUGIN_VERSION", "?"),
            _agent_file(),
            _systemd(),
            _installed(),
            _requests() or _droiddeck(),
        )
        shutil.rmtree(_downloads(), ignore_errors=True)
        # No systemd (DroidDeck): nothing else runs the background service.
        if not _systemd():
            asyncio.get_running_loop().run_in_executor(None, _start)

    async def _unload(self):
        _cancel_install()
        _stop_agent()

