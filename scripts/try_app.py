#!/usr/bin/env python3
"""Tries a downloaded Millroom as a user would: opens the app, then makes a part over MCP and sees it in the app.

    scripts/try_app.py PROGRAM [ARGUMENT]...    starts the app itself, in a folder of its own that is removed again
    scripts/try_app.py --at URL -- COMMAND...   the page is open already; COMMAND starts its MCP server
    scripts/try_app.py --link ...               either of them, and then MASSO Link 3: fetched from MASSO, started, asked,
                                                killed and stopped. Only with a copy that you can throw away
"""
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

PLATE = {
    "brief": "Plate with a pocket", "stock": [0, 0, -10, 100, 70, 0], "material": "pine", "origin": "Front left corner, top of the board",
    "shape": {"kind": "pocket", "x": 30, "y": 15, "width": 40, "height": 40, "depth": 4, "stepdown": 2, "stepover": 2.4,
              "clearance": 15, "rpm": 18000, "feed": 1200, "plunge": 300},
    "tool": {"name": "6 mm flat", "diameter": 6, "flute": 22, "stickout": 30, "holder": 32, "rpm_limit": 24000, "center_cut": True},
}


def get(url, data=None):
    body = None if data is None else json.dumps(data).encode()
    try:
        with urllib.request.urlopen(urllib.request.Request(url, body, {"Content-Type": "application/json"}), timeout=30) as answer:
            return json.load(answer)
    except urllib.error.HTTPError as e:
        raise RuntimeError(f"{url}: {e.read().decode()}") from None


def wait(what, ask, seconds=30):
    until = time.monotonic() + seconds
    while not (got := ask()):
        assert time.monotonic() < until, what
        time.sleep(0.3)
    return got


class Mcp:
    def __init__(self, command, env):
        self.process = subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8")
        self.id = 0
        self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "try_app", "version": "1"}})

    def ask(self, method, params):
        self.id += 1
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params}) + "\n")
        self.process.stdin.flush()
        return json.loads(self.process.stdout.readline())["result"]

    def tool(self, name, **given):
        answer = self.ask("tools/call", {"name": name, "arguments": given})
        out = json.loads(answer["content"][0]["text"])
        assert not answer.get("isError"), out
        return out

    def close(self):
        self.process.stdin.close()
        self.process.stdout.close()
        self.process.wait(15)


def make_a_part(url, command, env):
    mcp = Mcp(command, env)
    try:
        names = [t["name"] for t in mcp.ask("tools/list", {})["tools"]]
        made = mcp.tool("run_job", job=PLATE)
        print(f"MCP: {len(names)} tools, run_job says {made['status']}, {len(made['validation_loop'].get('findings', []))} findings to correct")
        assert made["live"]["previewed"], made["live"]
        shown = get(url + "/api/live")
        assert shown["job"]["brief"] == PLATE["brief"], shown["job"]
        feed, until = {}, time.monotonic() + 10
        while not feed.get("activity") and time.monotonic() < until:  # told beside the answer, a moment later
            feed = get(url + "/api/mcp")
            time.sleep(0.1)
        assert feed["connected"] == 1 and any(row["tool"] == "run_job" for row in feed["activity"]), feed
        print("The app shows the part, and the agent as connected")
    finally:
        mcp.close()


def press_the_button(url, user):
    """Lets the app add itself to an agent, and gives the entry that the agent will start."""
    done = get(url + "/api/connect", {"client": "cursor"})
    assert next(c for c in done["clients"] if c["id"] == "cursor")["added"], done
    entry = json.loads(Path(user, ".cursor", "mcp.json").read_text("utf-8"))["mcpServers"]["millroom"]
    print("The button wrote", json.dumps(entry))
    return entry


CODE = "Zq9#xW"  # made up, for an address that belongs to nobody (192.0.2.0/24 is for examples)


def fetch_link(url):
    """From nothing to a MASSO Link that answers, with what the page can do and nothing else."""
    def phase():
        now = get(url + "/api/link")
        assert not now["trouble"], now
        return now["phase"] == "running" and now
    now = get(url + "/api/link/choose", {"software": "v6"})
    assert now["phase"] == "none", now
    begun = time.monotonic()
    get(url + "/api/link/fetch", {})
    wait("MASSO Link did not start", phase, 240)
    made = get(url + "/api/link/machine", {"host": "192.0.2.7", "code": CODE})["machine"]
    assert made["connection"] in ("connecting", "offline"), made
    said = wait("MASSO Link did not answer", lambda: (s := get(url + "/api/controller"))["link"] and s)
    assert said["link"]["link"] == now["offer"]["version"] and not said["connected"], said
    print(f"MASSO Link {said['link']['link']} from {now['offer']['from']} answers on {now['system']}, {time.monotonic() - begun:.0f} s after the button")


def alive(pid):
    if os.name == "nt":
        return f'"{pid}"' in subprocess.run(["tasklist", "/fo", "csv", "/nh", "/fi", f"pid eq {pid}"], capture_output=True, text=True).stdout
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


def link_pid(home):
    try:
        return json.loads(Path(home, "out", "masso-link", "settings", "api.json").read_text("utf-8"))["pid"]
    except (OSError, ValueError):
        return None


def kill_link(url, home):
    first = link_pid(home)
    os.kill(first, signal.SIGTERM if os.name == "nt" else signal.SIGKILL)
    second = wait("MASSO Link was not started again", lambda: (p := link_pid(home)) != first and get(url + "/api/link")["phase"] == "running" and p)
    kept = get(url + "/api/controller/machines")["machines"]
    assert [m["host"] for m in kept] == ["192.0.2.7"] and kept[0]["code_set"], kept
    print("It was started again after a crash, and still has the machine and its code")
    # Windows lets nobody read the file that MASSO Link holds locked while it runs.
    files = [f for f in Path(home, "out").rglob("*") if f.is_file() and f.stat().st_size < 1e6 and not (os.name == "nt" and f.name == "engine.lock")]
    found = [f for f in files if CODE.encode() in f.read_bytes()]
    assert not found, found
    return second


def main(args):
    link = args[0] == "--link"
    args = args[link:]
    if args[0] == "--at":
        url = args[1].rstrip("/")
        make_a_part(url, args[3:], None)
        return link and fetch_link(url)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as home:
        # A user folder of its own, so the button never touches the settings of the one who runs this.
        user = Path(home, "user")
        (user / ".cursor").mkdir(parents=True)
        env = {**os.environ, "MILLROOM_HOME": home, "HOME": str(user), "USERPROFILE": str(user)}
        env.pop("MILLROOM_URL", None)
        if link and sys.platform == "darwin":
            # MASSO Link keeps a key in the keychain. This user folder has none, and macOS would ask on the screen.
            (user / "Library" / "Preferences").mkdir(parents=True)
            chain = str(user / "Library" / "Keychains" / "login.keychain-db")
            Path(chain).parent.mkdir()
            for step in (["create-keychain", "-p", "try", chain], ["list-keychains", "-d", "user", "-s", chain],
                         ["default-keychain", "-d", "user", "-s", chain], ["unlock-keychain", "-p", "try", chain], ["set-keychain-settings", chain]):
                subprocess.run(["security", *step], env=env, check=True)
        at = Path(home, "out", "open-at")

        def start():
            at.unlink(missing_ok=True)
            app = subprocess.Popen([*args, "start"], env=env)
            until = time.monotonic() + 60
            while not at.is_file():
                assert app.poll() is None and time.monotonic() < until, "The app did not start"
                time.sleep(0.2)
            return app, at.read_text()

        app, url = start()
        try:
            said = get(url + "/api/machine")
            print(f"Millroom {said['version']} is open at {url}")
            time.sleep(8)
            print("It has a window of its own" if get(url + "/api/front", {})["shown"] else "It is shown in the browser")
            command = press_the_button(url, user)
            make_a_part(url, [command["command"], *command["args"]], {**env, **command.get("env", {})})
            if link:
                fetch_link(url)
                pid = kill_link(url, home)
        finally:
            app.terminate()
            app.wait(20)
        if link:
            wait("MASSO Link was left behind when Millroom stopped", lambda: not alive(pid), 15)
            app, url = start()
            try:
                wait("MASSO Link did not start with Millroom", lambda: get(url + "/api/link")["phase"] == "running")
                pid = link_pid(home)
            finally:
                app.kill()
                app.wait(20)
            wait("MASSO Link was left behind when Millroom was killed", lambda: not alive(pid), 15)
            print("It stops with Millroom, also when Millroom is killed, and starts with it again")


if __name__ == "__main__":
    main(sys.argv[1:])
