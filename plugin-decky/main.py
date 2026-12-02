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
soon as the plugin is loaded. It stops when the plugin does."""

import asyncio
import json
import os
import pwd
import subprocess
import threading
import time
import urllib.error
import urllib.request

import decky

SERVICE = "ludonimbus-agent.service"
# How long a freshly started service has to answer.
START_WAIT_SECS = 15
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


def _systemctl(*args: str):
    """`systemctl --user …` for the Deck's user: (exit code, what it said).
    Decky starts plugin backends without the user's session, so the user's
    runtime folder and session bus are given; a backend running as root
    reaches the user's manager with `--machine`."""
    env = dict(os.environ)
    cmd = ["systemctl", "--user"]
    if os.geteuid() == 0:
        cmd.append(f"--machine={_user()}@")
    else:
        run = f"/run/user/{os.getuid()}"
        env["XDG_RUNTIME_DIR"] = run
        env["DBUS_SESSION_BUS_ADDRESS"] = f"unix:path={run}/bus"
        env["HOME"] = _home()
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


def _run_agent():
    """Run the background service: None, or why it couldn't be started."""
    global _own, _tried
    _tried = time.monotonic()
    if _own is not None and _own.poll() is None:
        return None
    env = dict(os.environ)
    # Decky's own Python libraries (PyInstaller's), which other programs must not load.
    env.pop("LD_LIBRARY_PATH", None)
    if env.get("LD_LIBRARY_PATH_ORIG"):
        env["LD_LIBRARY_PATH"] = env["LD_LIBRARY_PATH_ORIG"]
    env["HOME"] = _home()
    kw = {}
    if os.geteuid() == 0 and _user() != "root":
        try:
            u = pwd.getpwnam(_user())
            kw = {"user": u.pw_uid, "group": u.pw_gid, "extra_groups": []}
            env["USER"] = env["LOGNAME"] = u.pw_name
        except KeyError:
            pass
    # The shell opens the script: nothing depends on how it may be executed.
    cmd = ["/bin/sh", _opener(), "--agent", "--parent", str(os.getpid())]
    try:
        out = open(_log_file(), "ab")
    except OSError:
        out = open(os.devnull, "ab")
    why = None
    with out:
        # Plainly, then without a session of its own.
        for more in ({"start_new_session": True}, {}):
            try:
                _own = subprocess.Popen(cmd, env=env, cwd="/", stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT, **more, **kw)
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


def _start():
    """The blocking part of `Plugin.start_service`, one at a time (the plugin
    starts the service when it is loaded, the panel's button may too)."""
    with _lock:
        return _start_now()


def _start_now():
    if _answers():
        return {"ok": True, "already": True}
    unit = _service_installed() and _systemd()
    if unit:
        code, said = _systemctl("start", SERVICE)
    elif os.path.isfile(_opener()):
        said = _run_agent()
        code = 0 if said is None else 1
    else:
        decky.logger.error("no background service to start: neither the unit (systemd: %s) nor %s", _systemd(), _opener())
        return {"ok": False, "error": "notInstalled", "detail": _opener()}
    if code != 0:
        decky.logger.error("the background service: %s", said)
        return {"ok": False, "error": "failed", "detail": said}
    for _ in range(START_WAIT_SECS * 2):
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


class Plugin:
    async def request(self, method: str, path: str):
        """Call the local API. Returns {"ok": bool, "status": int, "body": ...}."""
        if method not in ("GET", "POST") or not path.startswith("/v1/"):
            return {"ok": False, "status": 400, "body": {"error": "bad request"}}
        # Off the event loop: a slow answer must not hold up Decky.
        loop = asyncio.get_running_loop()
        r = await loop.run_in_executor(None, _call, method, path)
        # Nothing answers where only the plugin runs the service: again, not more often than it takes.
        if r["status"] == 0 and not _systemd() and time.monotonic() - _tried > RETRY_SECS and not _lock.locked():
            loop.run_in_executor(None, _start)
        return r

    async def about(self):
        """What the panel says when nothing answers: this plugin's version, and whether it can run the service."""
        return {"version": getattr(decky, "DECKY_PLUGIN_VERSION", "") or "", "systemd": _systemd(), "opener": os.path.isfile(_opener()), "log": _log_file()}

    async def start_service(self):
        """Start the background service and wait until it answers.
        Returns {"ok": bool, "error": "notInstalled" | "failed" | "noAnswer", "detail": str}."""
        return await asyncio.get_running_loop().run_in_executor(None, _start)

    async def _main(self):
        decky.logger.info("Ludonimbus plugin %s loaded; agent file: %s, systemd: %s, opener there: %s", getattr(decky, "DECKY_PLUGIN_VERSION", "?"), _agent_file(), _systemd(), os.path.isfile(_opener()))
        # No systemd (DroidDeck): nothing else runs the background service.
        if not _systemd():
            asyncio.get_running_loop().run_in_executor(None, _start)

    async def _unload(self):
        _stop_agent()

