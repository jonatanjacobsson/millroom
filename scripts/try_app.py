#!/usr/bin/env python3
"""Tries a downloaded Millroom as a user would: opens the app, then makes a part over MCP and sees it in the app.

    scripts/try_app.py PROGRAM [ARGUMENT]...    starts the app itself, in a folder of its own that is removed again
    scripts/try_app.py --at URL -- COMMAND...   the page is open already; COMMAND starts its MCP server
"""
import json
import os
import subprocess
import sys
import tempfile
import time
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
    with urllib.request.urlopen(urllib.request.Request(url, body, {"Content-Type": "application/json"}), timeout=20) as answer:
        return json.load(answer)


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


def main(args):
    if args[0] == "--at":
        return make_a_part(args[1].rstrip("/"), args[3:], None)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as home:
        # A user folder of its own, so the button never touches the settings of the one who runs this.
        user = Path(home, "user")
        (user / ".cursor").mkdir(parents=True)
        env = {**os.environ, "MILLROOM_HOME": home, "HOME": str(user), "USERPROFILE": str(user)}
        env.pop("MILLROOM_URL", None)
        app = subprocess.Popen([*args, "start"], env=env)
        try:
            at, until = Path(home, "out", "open-at"), time.monotonic() + 60
            while not at.is_file():
                assert app.poll() is None and time.monotonic() < until, "The app did not start"
                time.sleep(0.2)
            url = at.read_text()
            said = get(url + "/api/machine")
            print(f"Millroom {said['version']} is open at {url}")
            time.sleep(8)
            print("It has a window of its own" if get(url + "/api/front", {})["shown"] else "It is shown in the browser")
            command = press_the_button(url, user)
            make_a_part(url, [command["command"], *command["args"]], {**env, **command.get("env", {})})
        finally:
            app.terminate()
            app.wait(20)


if __name__ == "__main__":
    main(sys.argv[1:])
