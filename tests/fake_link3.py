"""A made-up MASSO Link 3 on 127.0.0.1. Its answers are the examples of MASSO's own API pages of 21 December 2026.

It is no proof of how the real program behaves: research/masso/v6-support.md lists what is unknown.
"""
import base64
import copy
import json
import secrets
import struct
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ID = "3f9a2c4b7d1e5a60"
IP = "192.168.1.50"
CODE = "Qz7#kP"
TYPES = (".nc", ".txt", ".cnc", ".tap", ".eia", ".htg", ".wiz", ".gcode", ".ngc", ".dxf")
FIRMWARE = "6.00.04b"
TOOLS = [
    {"tool": 1, "type": "End mill", "typeId": 1, "name": "6 mm flat end mill", "diameter": 6, "zOffset": -31.25, "lifeUsed": 42,
     "lifeLimit": 120, "lifeUnit": "min", "runTimeSec": 2520, "lifePercent": 35, "lifeTracking": False, "wornOut": False,
     "maxRpm": 24000, "direction": "cw", "slot": 3, "flutes": 2, "material": "carbide", "notes": "Carbide, 2 flutes",
     "inSpindle": True, "changed": False, "head": None, "readOnly": False, "readOnlyReason": None},
    {"tool": 105, "type": None, "typeId": 0, "name": "Knife 1", "inSpindle": False, "changed": False,
     "head": {"kind": "knife", "name": "Knife 1"}, "readOnly": True,
     "readOnlyReason": "Tool 105 (Knife 1) is set on the controller: F1 > Multi-head"},
]


def as_sent(value):
    """The machine keeps sizes as 32-bit numbers: 34.9 comes back as 34.900001525878906."""
    return struct.unpack("f", struct.pack("f", value))[0] if isinstance(value, float) else value


# Drawn by the_picture_of_the_simulator in rust/crates/masso/src/link3/screen.rs: F2 with line 122 marked.
SCREEN = Path(__file__).parent / "fixtures/masso-screen.png"


class FakeLink3:
    def __init__(self, folder):
        self.file = Path(folder) / "api.json"
        self.asked = []  # (method, path, body) that were let in
        self.stored = {}  # name -> bytes on the made-up USB drive
        self.refuse = []  # [method, start of the path, status, error id, headers, times]
        self.steps = 3  # questions before a transfer is done
        self.fails = None  # error of every transfer
        self.stuck = False
        self.transfers = {}
        self.streams = []
        self.server = None
        self.machine = {
            "id": ID, "name": "My Mill", "ip": IP, "connection": "connected", "state": "ready", "busy": "none", "serial": 12345,
            "model": "G3", "machineType": "mill", "firmware": FIRMWARE, "toolInSpindle": 1, "activeHead": None, "wifi": None,
            "clock": {"set": True, "reason": None}, "waiting": None, "alarm": None,
            "job": {"file": "Plate 4 holes.nc", "percent": 42, "runTimeSec": 372}, "partsCounter": 12, "lastSeen": "2026-11-23T05:10:12Z",
        }
        self.machines = [self.machine]
        self.codes = {ID: CODE}
        self.tools = copy.deepcopy(TOOLS)  # what the machine has
        self.staged = {}  # number -> row that waits in MASSO Link
        self.revision = 2864381954
        self.reads = 0  # the seconds of readAt
        self.sends = []
        self.send_code = 0  # how the next send ends, by the vendor's code
        self.mangle = None  # changes a row while the machine saves it
        self.slow = []  # (Event, Event) for a status answer that is held back
        self.headless = None  # what POST /shutdown does; only the engine without a window has it

    # ------------------------------------------------ the engine
    def start(self):
        fake = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *args):
                pass

            def answer(self, status, value, headers=()):
                raw = json.dumps(value).encode()
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                for k, v in headers:
                    self.send_header(k, v)
                self.send_header("Content-Length", str(len(raw)))
                self.send_header("Connection", "close")
                self.end_headers()
                self.wfile.write(raw)
                self.close_connection = True

            def no(self, status, error, message="", headers=()):
                self.answer(status, {"error": error, "message": message}, headers)

            def handle_any(self):
                path = self.path.removeprefix("/v1")
                size = int(self.headers.get("Content-Length") or 0)
                body = json.loads(self.rfile.read(size)) if size else None
                if path != "/version" and self.headers.get("Authorization") != f"Bearer {fake.token}":
                    return self.no(401, "unauthorized", "Missing or wrong token")
                fake.asked.append((self.command, path, body))
                for rule in fake.refuse:
                    if rule[0] == self.command and path.startswith(rule[1]) and rule[5] > 0:
                        rule[5] -= 1
                        return self.no(rule[2], rule[3], "made up", rule[4])
                fake.route(self, self.command, path, body)

            do_GET = do_POST = do_PATCH = do_DELETE = handle_any

        class Quiet(ThreadingHTTPServer):
            daemon_threads = True

            def handle_error(self, request, client_address):
                pass  # the program closes the event stream when it wants

        self.server = Quiet(("127.0.0.1", 0), Handler)
        self.token = secrets.token_hex(24)
        threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.02}, daemon=True).start()
        self.file.write_text(json.dumps({"port": self.server.server_port, "token": self.token, "pid": 4242, "api": "1.0", "link": "3.00",
                                         "host": "SHOP-PC", "started": "2026-11-23T05:00:00Z"}))
        return self

    def stop(self, tidy=True):
        """A program that is killed leaves its api.json behind."""
        self.server.shutdown()
        self.server.server_close()
        self.streams.clear()
        if tidy:
            self.file.unlink(missing_ok=True)

    def restart(self):
        self.stop()
        self.start()

    def change(self, event="machine.status", **fields):
        self.machine.update(fields)
        self.tell(event, self.machine)

    def tell(self, event, data):
        text = f"event: {event}\ndata: {json.dumps(data)}\n\n".encode()
        for stream in list(self.streams):
            try:
                stream.write(b"%x\r\n%s\r\n" % (len(text), text))
                stream.flush()
            except (OSError, ValueError):
                self.streams.remove(stream)

    # ------------------------------------------------ the routes
    def route(self, web, method, path, body):
        path, _, query = path.partition("?")
        parts = path.strip("/").split("/")
        if path == "/version":
            return web.answer(200, {"api": "1.0", "link": "3.00", "host": "SHOP-PC"})
        if path == "/events":
            return self.events(web)
        if path == "/shutdown" and method == "POST":
            if not self.headless:
                return web.no(409, "window_app", "The MASSO Link window runs the engine")
            web.answer(202, {"stopping": True})
            return self.headless()
        if path == "/machines" and method == "GET":
            return web.answer(200, [{k: m.get(k) for k in ("id", "name", "ip", "connection", "busy", "serial")} | {"pinSet": True} for m in self.machines])
        if path == "/machines" and method == "POST":
            made = {"id": "b81e07d2c44a9f13", "name": body["name"], "ip": body["ip"], "myNetwork": False, "massoFolder": "", "pinSet": True,
                    "connection": "connecting", "pinWaitSec": 0}
            right = body["pin"] == CODE
            self.machines.append({**self.machine, **made, "connection": "connected" if right else "pin_required", "pinWaitSec": 0 if right else 30})
            return web.answer(201, made)
        if parts[:2] == ["tools", "send"]:
            return self.tools_sent(web, method, parts[2:], body)
        if parts[0] == "transfers":
            return self.transfer(web, method, parts[1])
        machine = next((m for m in self.machines if len(parts) > 1 and m["id"] == parts[1]), None)
        if parts[0] != "machines" or machine is None:
            return web.no(404, "machine_not_found", "No such machine")
        what = "/".join(parts[2:])
        if method == "PATCH" and not what:
            right = body.get("pin") == CODE
            machine.update(connection="connected" if right else "pin_required", name=body.get("name", machine["name"]), ip=body.get("ip", machine["ip"]))
            return web.answer(200, {k: machine[k] for k in ("id", "name", "ip", "connection")})
        if what == "status":
            short = ("id", "name", "ip", "connection", "state", "busy", "lastSeen", "pinWaitSec", "holderIp")
            now = copy.deepcopy(machine if machine["connection"] == "connected" else {k: machine[k] for k in short if k in machine})
            if self.slow:  # this answer is made now and arrives later
                on_its_way, arrive = self.slow.pop()
                on_its_way.set()
                arrive.wait(4)
            return web.answer(200, now)
        if what == "tools":
            return web.answer(200, self.table())
        if what.startswith("tools/"):
            return self.tools_changed(web, method, parts[3], body)
        if what == "screen":
            return web.answer(200, {"machine": ID, "width": 768, "height": 1024, "frameId": 1969294865, "at": "2026-11-27T13:58:17", "ms": 890,
                                    "cursor": {"x": 1, "y": 1, "shown": True, "style": "orange"}, "png": base64.b64encode(SCREEN.read_bytes()).decode()})
        if what == "wifi":
            return web.answer(200, {"machine": ID, "rssi": -77, "percent": 46, "quality": "weak", "channel": 6, "ageSec": 0})
        if what == "maintenance":
            return web.answer(200, {"machine": ID, "spindleHours": 12.5, "lubricationHours": 30, "lubricationRemindHours": 50, "lubricationDue": False, "ageSec": 0})
        if what in ("files", "files/check") and method == "POST":
            return self.file_asked(web, machine, Path(body["path"]), what, body)
        return web.no(404, "not_found", "No such path")

    def table(self):
        rows = {t["tool"]: t for t in self.tools} | self.staged
        return {"machine": ID, "count": 118, "readAt": f"2026-11-23T05:02:{30 + self.reads}Z", "live": True, "extended": True, "toolWrite": True,
                "units": "mm", "revision": self.revision, "writable": 100, "changes": len(self.staged), "tools": [rows[n] for n in sorted(rows)]}

    def tools_changed(self, web, method, what, body):
        if (method, what) == ("POST", "read"):
            self.reads += 1
            self.staged.clear()
            return web.answer(202, {"reading": True})
        if (method, what) == ("DELETE", "changes"):
            undone = len(self.staged)
            self.staged.clear()
            return web.answer(200, {"undone": undone})
        if method != "PATCH" or not what.isdigit() or not 1 <= int(what) <= 118:
            return web.no(422, "invalid_tool", "No such tool")
        number = int(what)
        if number > 100:
            return web.no(422, "tool_read_only", "Set on the controller: F1 > Multi-head")
        row = next((t for t in self.tools if t["tool"] == number), {"tool": number, "name": "", "inSpindle": False, "head": None, "readOnly": False})
        row = copy.deepcopy(self.staged.get(number, row))
        if body.get("clear"):
            row = {"tool": number, "name": "", "type": None, "diameter": 0, "zOffset": 0, "inSpindle": row["inSpindle"], "head": None, "readOnly": False}
        for key, value in body.items():
            if isinstance(value, dict):
                row[key] = {**row.get(key, {}), **value}
                if key == "offsets" and "z" in value:
                    row["zOffset"] = value["z"]
            elif key != "clear":
                row[key] = value
        self.staged[number] = {**row, "changed": True}
        return web.answer(200, self.staged[number])

    def tools_sent(self, web, method, rest, body):
        if method == "POST":
            if not self.staged:
                return web.no(409, "nothing_to_send", "No changes")
            made = {"id": len(self.sends) + 1, "batch": len(self.sends) + 1, "machine": body["machines"][0], "from": body["from"], "scope": body["scope"],
                    "tools": len(self.staged), "state": "running", "code": None, "message": ""}
            self.sends.append(made)
            return web.answer(202, {"batch": made["batch"], "sends": [dict(made)]})
        send = self.sends[int(rest[0]) - 1]
        if send["state"] == "running" and self.send_code == 0:
            for number, row in self.staged.items():
                row = {k: as_sent(v) for k, v in row.items() if k != "resetLife"} | {"changed": False} | ({"lifeUsed": 0} if row.get("resetLife") else {})
                self.tools = [t for t in self.tools if t["tool"] != number] + ([(self.mangle or dict)(row)] if row["name"] else [])
            self.staged.clear()
            self.revision += 1
            send.update(state="done", code=0, message="Updated")
        elif send["state"] == "running":
            send.update(state="failed", code=self.send_code, message="made up")
        return web.answer(200, {"batch": send["batch"], "sends": [send]})

    def file_asked(self, web, machine, file, what, body):
        if not file.is_absolute() or not file.is_file():
            return web.no(422, "file_not_found", "No such file")
        if file.suffix.lower() not in TYPES:
            return web.no(422, "file_type_not_allowed")
        if what == "files/check":
            names = {t["tool"]: t["name"] for t in self.tools}

            def missing(n):  # the real one does not know the heads of F1, seen 2026-12-28
                return n not in names or n > 100
            words = [w for line in file.read_text().splitlines() for w in line.split("(")[0].split()]
            used = sorted({int(w[1:]) for w in words if w[:1] == "T" and w[1:].isdigit()})
            rows = [{"number": n, "name": names.get(n), "missing": missing(n)} for n in used]
            return web.answer(200, {"file": file.name, "toolTableRead": True, "tools": rows, "missing": [n for n in used if missing(n)]})
        if body.get("ifBusy") == "fail" and machine["busy"] != "none":
            return web.no(409, "machine_busy", "My Mill is sending or syncing")
        data = file.read_bytes()
        made = {"id": f"t{len(self.transfers) + 1}-9C2F", "machine": machine["id"], "client": web.headers.get("X-Masso-Client"), "path": str(file),
                "file": file.name, "folder": body.get("folder"), "kind": "file", "state": "queued", "percent": 0, "filesDone": 0, "filesTotal": 1,
                "size": len(data), "queuedAt": "2026-11-23T05:12:40Z", "startedAt": None, "doneAt": None, "error": None}
        self.transfers[made["id"]] = [made, data, 0]
        return web.answer(202, made)

    def transfer(self, web, method, tid):
        if tid not in self.transfers:
            return web.no(404, "transfer_not_found")
        row = self.transfers[tid]
        t, data, _ = row
        ended = t["state"] not in ("queued", "sending")
        if method == "DELETE":
            if ended:
                return web.no(409, "transfer_finished", "Already finished")
            t["state"] = "cancelled"
            return web.answer(200, t)
        if not ended and not self.stuck:
            row[2] += 1
            t["state"], t["percent"] = "sending", min(99, 100 * row[2] // self.steps)
            if row[2] >= self.steps and self.fails:
                t["state"], t["error"] = "failed", {"error": self.fails, "message": "made up", "code": 3}
            elif row[2] >= self.steps:
                t["state"], t["percent"], t["filesDone"] = "done", 100, 1
                self.stored[t["file"]] = data
        return web.answer(200, t)

    def events(self, web):
        web.send_response(200)
        web.send_header("Content-Type", "text/event-stream")
        web.send_header("Transfer-Encoding", "chunked")
        web.end_headers()
        self.streams.append(web.wfile)
        self.tell("machine.status", self.machine)
        while web.wfile in self.streams:
            time.sleep(0.05)
        web.close_connection = True
