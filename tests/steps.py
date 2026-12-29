"""Asks one running Millroom everything that its answers are recorded for. test_answers.py starts this.

    python -m tests.steps PROJECT_COPY ANSWERS.json PROGRAM GROUP...

It runs in a network namespace of its own with loopback only, with the copy of the project at /mnt: the machine
and the cameras cannot be reached, and stated paths are always the same.
"""
import base64
import hashlib
import http.client
import json
import os
import re
import shutil
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path("/mnt")
PORT = 8765
rows = []


def setup():
    subprocess.run(["mount", "--bind", COPY, str(ROOT)], check=True)
    subprocess.run(["ip", "link", "set", "lo", "up"], check=True)
    names = [i[1] for i in socket.if_nameindex()]
    assert names == ["lo"], f"not alone in the network namespace: {names}"
    os.chdir(ROOT)
    # Where Lua 5.4 is not installed, 5.5 stands in: the drafts use nothing that 5.5 changed.
    if not shutil.which("lua5.4") and shutil.which("lua5.5"):
        tools = Path(tempfile.mkdtemp())
        (tools / "lua5.4").symlink_to(shutil.which("lua5.5"))
        os.environ["PATH"] = f"{tools}:{os.environ['PATH']}"
    os.environ["MILLROOM_URL"] = f"http://127.0.0.1:{PORT}"
    os.environ["MILLROOM_ROOT"] = str(ROOT)


def shorten(raw):
    return {"sha256": hashlib.sha256(raw).hexdigest(), "bytes": len(raw)}


def http_step(name, path, data=None, *, method=None, headers=None, raw=None, record=True, allow=None, why=None):
    """One request. Returns the decoded answer."""
    head = dict(headers or {})
    body = raw
    if data is not None:
        body = json.dumps(data).encode()
    if body is not None and "Content-Type" not in head:
        head["Content-Type"] = "application/json"
    method = method or ("GET" if body is None else "POST")
    begun = time.monotonic()
    link = http.client.HTTPConnection("127.0.0.1", PORT, timeout=600)
    try:
        link.request(method, path, body=body, headers=head)
        got = link.getresponse()
        content = got.read()
        shown = {k.lower(): v for k, v in got.getheaders() if k.lower() not in ("date", "server")}
        value = shorten(content)
        if shown.get("content-type", "").startswith("application/json"):
            shown.pop("content-length", None)  # the number of digits and the key order may differ
            value = json.loads(content)
        elif got.status >= 400:
            shown.pop("content-length", None)
            value = None
        answer = {"status": got.status, "headers": shown, "body": value}
    except (OSError, http.client.HTTPException) as e:
        answer, value = {"dropped": type(e).__name__}, None
    finally:
        link.close()
    small = len(json.dumps(answer)) < 60_000 and (body is None or len(body) < 60_000)
    rows.append({
        "name": name, "seconds": time.monotonic() - begun, "answer": answer, "record": record and small, "allow": allow, "why": why,
        "request": {"method": method, "path": path, "headers": head, "body": body.decode("utf-8", "replace") if body and small else None},
    })
    return value


def note(name, answer, begun=None, **more):
    rows.append({"name": name, "seconds": time.monotonic() - begun if begun else 0, "answer": answer, **more})


def read(name):
    return json.loads((ROOT / name).read_text())


def files(folder, skip=()):
    """Names and contents below a folder."""
    out = {}
    for path in sorted(folder.rglob("*")):
        rel = str(path.relative_to(folder))
        if path.is_file() and not any(s in rel for s in skip):
            raw = path.read_bytes()
            try:
                out[rel] = json.loads(raw) if path.suffix == ".json" else raw.decode()
            except ValueError:
                out[rel] = shorten(raw)
    return out


def setup_job(**more):
    return {**read("examples/setup.json"), **more}


def nc_job(source, **more):
    job = setup_job(source=source, **more)
    del job["rectangle"]
    return job


def example(name):
    job = read(f"examples/{name}.json")
    if name == "rectangle":
        return setup_job(rectangle=job)
    return job if name in ("setup", "toolbox") else {k: v for k, v in setup_job(**job).items() if k != "rectangle"}


PROGRAMS = {
    "rapid in stock": "G21 G17 G54 G90\nG0 Z6\nX10 Y10\nG0 Z-1\nM30",
    "arcs": "G21 G17 G54 G90 G94\nT1 M6\nS8000 M3\nG0 Z6\nG0 X20 Y20\nG1 Z-1 F90\nG2 X30 Y30 I10 J0 F300\nG3 X20 Y20 I-10 J0\nG0 Z6\nM5\nM30",
    "unknown words": "G21 G90\nG5.1 Q1\nG0 X1\nM999\n#1=2\nM30",
    "lowercase and comments": "%\n(part)\ng21 g90 g17 g54\ng0 z5 ; up\ng0x1y2\ng1z-.5f50\ng0z5\nm30\n%",
    "rotary": "G21 G90 G17 G54 G94\nS8000 M3\nG0 Z20\nG0 X10 Y0 A0\nG1 Z9 F100\nG1 X40 A360 F500\nG0 Z20\nM5\nM30",
    "tool change": "G21 G17 G54 G90\nT1 M6\nG43 H1\nS8000 M3\nG0 Z6\nX10 Y10\nG1 Z-1 F90\nX30 F300\nG0 Z6\nT2 M6\nG43 H2\nG0 X10 Y30\nG1 Z-2 F90\nX30\nG0 Z6\nM5\nM30",
    "no end": "G21 G90\nG0 X1",
    "inch": "G20 G90\nG0 X1\nM30",
    "å in comment": "(spår å ä ö · 10 mm)\nG21 G90 G17 G54\nG0 Z5\nM30\n",
}


def static(step):
    for path in ["/", "/old", "/old/", "/old?x=1", "/guide", "/look.mjs", "/bench.html", "/export.mjs", "/index.html", "/nope", "/web/look.mjs", "/../machine.json", "/%2e%2e/machine.json",
                 "/vendor/../look.mjs", "/look.mjs?x=1", "/look.mjs#x", "//look.mjs", "/api/bench/none.nc", "/api/bench/../x.nc",
                 "/machine.json", "/private/x", "/api/nope", "/api/bench/x.txt"]:
        step("GET " + path, path)
    host = f"127.0.0.1:{PORT}"
    for title, head in {
        "other host": {"Host": "example.com"}, "no port": {"Host": "127.0.0.1"}, "localhost": {"Host": f"localhost:{PORT}"},
        "other origin": {"Origin": "http://example.com"}, "own origin": {"Origin": "http://" + host},
        "https origin": {"Origin": "https://" + host}, "null origin": {"Origin": "null"},
    }.items():
        step("profile · " + title, "/api/profile", headers=head)
        step("tools post · " + title, "/api/tools", {}, headers=head)
        step("page · " + title, "/", headers=head)
    for method in ("PUT", "DELETE", "HEAD", "OPTIONS", "PATCH"):
        step(method, "/api/profile", method=method)
    for title, raw, head in [
        ("no body", b"", {}), ("not JSON", b"{", {}), ("a list", b"[1]", {}), ("a number", b"1", {}), ("other type", b"{}", {"Content-Type": "text/plain"}),
        ("type with charset", b"{}", {"Content-Type": "application/json; charset=utf-8"}), ("not UTF-8", b'{"a":"\xff"}', {}),
        ("BOM", b"\xef\xbb\xbf{}", {}), ("nothing", b"null", {}),
    ]:
        step("review · " + title, "/api/review", raw=raw, headers=head,
             allow=r"\.body\.error$" if title in ("no body", "not JSON", "not UTF-8", "BOM", "other type") else None,
             why="wording of a JSON syntax error, and 64 MB in place of 24 MB")
    step("post to a page", "/app.mjs", {})
    step("post to /", "/", {})
    step("too large", "/api/review", raw=b"{}", headers={"Content-Length": "64000001"}, record=False,
         allow=r"\.body\.error$", why="Rust takes 64 MB, Python 24 MB")


def reads(step):
    for path in ["/api/profile", "/api/measured", "/api/tools", "/api/jobs", "/api/evidence", "/api/mcp", "/api/live", "/api/series",
                 "/api/bench", "/api/playbook", "/api/render/latest", "/api/archive", "/api/archive/x", "/api/archive/-1", "/api/archive/999",
                 "/api/series/1/1", "/api/series/x", "/api/seriesx", "/api/validate", "/api/validate/none", "/api/validate/a/b",
                 "/api/render/run-x/case", "/api/render/none", "/api/controller", "/api/controller/nope", "/api/controller/files",
                 "/api/controller/download", "/api/review", "/api/stock", "/api/export", "/api/insight", "/api/probe", "/api/handoff", "/api/camerasx"]:
        step("GET " + path, path)
    step("GET /api/cad", "/api/cad", record=False)


def reviews(step):
    done = {}
    for name in ("setup", "rectangle", "pocket", "circle", "toolbox"):
        done[name] = step(f"review · {name}", "/api/review", example(name))
    for name, source in PROGRAMS.items():
        done[name] = step(f"review · {name}", "/api/review", nc_job(source))
        step(f"insight · {name}", "/api/insight", {"source": source})
        step(f"stock · {name}", "/api/stock", {"job": nc_job(source), "source": source}, record=False)
        step(f"stock rotary · {name}", "/api/stock", {"job": nc_job(source), "source": source, "rotary": True}, record=False)
        step(f"playbook · {name}", "/api/playbook", {"job": nc_job(source)})
    for name in ("setup", "toolbox"):
        step(f"stock · {name}", "/api/stock", {"job": read(f"examples/{name}.json")}, record=False)
        step(f"stock again · {name}", "/api/stock", {"job": read(f"examples/{name}.json")}, record=False)
        step(f"playbook · {name}", "/api/playbook", {"job": read(f"examples/{name}.json")})
    tool = read("examples/setup.json")["tool"]
    for title, job in {
        "empty": {}, "fixture hit": setup_job(fixtures=[[25, 5, 0, 30, 18, 12]]), "holder hit": setup_job(fixtures=[[25, 17, 0, 30, 19, 30]]),
        "bad stock": setup_job(stock=[0, 0, 1]), "reversed stock": setup_job(stock=[80, 0, -12, 0, 55, 0]), "text stock": setup_job(stock="80x55"),
        "stock on the table": setup_job(stock=[0, 0, 0, 80, 55, 12]), "no tool": {k: v for k, v in setup_job().items() if k != "tool"},
        "no material": {k: v for k, v in setup_job().items() if k != "material"}, "no fixtures": {k: v for k, v in setup_job().items() if k != "fixtures"},
        "not center cutting": setup_job(tool={**tool, "center_cut": False, "flute": 1, "rpm_limit": 5000}),
        "ball": setup_job(tool={**tool, "tip": "ball"}), "tapered ball": setup_job(tool={**tool, "shape": "tapered_ball", "diameter": 5.5, "tip_radius": .8, "angle_deg": 4.5}),
        "bad tapered ball": setup_job(tool={**tool, "shape": "tapered_ball", "diameter": 1.6, "tip_radius": .8, "angle_deg": 4.5}),
        "v bit": setup_job(tool={**tool, "tip": "v", "angle_deg": 60}), "negative diameter": setup_job(tool={**tool, "diameter": -6}),
        "text diameter": setup_job(tool={**tool, "diameter": "6"}), "incomplete tool": setup_job(tool={"name": "x", "diameter": 6}),
        "bool diameter": setup_job(tool={**tool, "diameter": True}), "unknown generator": setup_job(generator="x"),
        "whole float": setup_job(stock=[0.0, 0, -12.0, 80, 55, 0]), "source and shape": setup_job(source="G21\nM30"),
        "too deep": setup_job(rectangle={**setup_job()["rectangle"], "depth": 20}), "odd step": setup_job(rectangle={**setup_job()["rectangle"], "stepdown": .7, "depth": 1.9}),
        "outside": setup_job(rectangle={**setup_job()["rectangle"], "x": 60}), "zero step": setup_job(rectangle={**setup_job()["rectangle"], "stepdown": 0}),
        "circle": setup_job(rectangle=None, shape={"kind": "circle", "x": 40, "y": 27, "diameter": 20, "depth": 3, "stepdown": 1, "clearance": 5, "rpm": 8000, "feed": 300, "plunge": 90}),
        "source is a number": nc_job(5), "empty source": nc_job(" "), "very long name": setup_job(brief="å" * 5000), "null job": {"a": None},
        "tools list": nc_job(PROGRAMS["tool change"], tools=[{**tool, "number": 1}, {**tool, "number": 2, "diameter": 3, "flute": 1}]),
        "setup": setup_job(setup={"plate_height_mm": 20}), "body": setup_job(tool={**tool, "collet_nut": {"diameter": 30, "length": 15}, "shank": 6}),
        "breakthrough": setup_job(breakthrough_allowance_mm=.5),
    }.items():
        job = {k: v for k, v in job.items() if k != "rectangle" or v is not None}
        done[title] = step(f"review · {title}", "/api/review", job)
        step(f"playbook · {title}", "/api/playbook", job)
        step(f"stock · {title}", "/api/stock", {"job": job}, record=False)
    for title, data in {"no job": {}, "archive": {"archive": 0}, "bad archive": {"archive": 999}, "text archive": {"archive": "x"}, "job is text": {"job": "x"}}.items():
        step(f"stock · {title}", "/api/stock", data, record=False)
        step(f"playbook · {title}", "/api/playbook", data, record=False)
    for name in ("review", "playbook"):  # not recorded: needs Lua 5.4
        step(name + " · lua", "/api/" + name, setup_job(generator="lua"), record=False)
    good = done["setup"]
    if good and "report" in good:
        for title, sha in {"own": good["report"].get("sha256"), "other": "0" * 64}.items():
            step(f"playbook · {title} digest", "/api/playbook", {"job": good["job"], "source": good["source"], "report": {"sha256": sha}})
    for title, data in {"none": {}, "blank": {"source": " "}, "number": {"source": 4}}.items():
        step("insight · " + title, "/api/insight", data)
    big = "G21 G17 G54 G90\nG0 Z6\n" + "G0 X10 Y10\nG0 X11 Y10\n" * 30000 + "M30\n"
    step("review · 60,000 lines", "/api/review", nc_job(big), record=False)
    step("review · too many lines", "/api/review", nc_job("G21\n" * 1000001), record=False,
         allow=r"\.body\.error$", why="Rust takes 1,000,000 lines, Python 200,000")
    return good


def storage(step):
    tool = {**read("examples/setup.json")["tool"], "number": "P1", "revision": "A"}
    for title, data in {"complete": tool, "again": tool, "empty": {}, "no number": {k: v for k, v in tool.items() if k != "number"},
                        "å": {**tool, "name": "Fräs 6 mm · å", "number": 7}, "bad diameter": {**tool, "diameter": "x"}}.items():
        step("save tool · " + title, "/api/tools", data)
    step("save job", "/api/jobs", setup_job())
    step("save bad job", "/api/jobs", {"brief": "x"})
    step("tools", "/api/tools")
    step("jobs", "/api/jobs")
    for title, data in {"values": {"page": "f7", "values": {"a": "1", "b": " x ", "": "z"}}, "key": {"page": "f8", "key": "k", "value": "å"},
                        "clear": {"page": "f7", "key": "a", "value": ""}, "bad page": {"page": "f1"}, "no values": {"page": "f7"},
                        "number": {"page": "f7", "values": {"n": 2.5, "t": True, "nothing": None}}, "long": {"page": "f7", "values": {"l" * 500: "v" * 9000}},
                        "list": {"page": "f7", "values": [1]}}.items():
        step("evidence · " + title, "/api/evidence", data)
    step("evidence", "/api/evidence")
    groove = setup_job(brief="Series groove")
    other = setup_job(rectangle={**groove["rectangle"], "x": 20, "depth": 1})
    for title, data in {
        "new": {"job": groove, "name": "First step"}, "second": {"job": other, "number": 1, "name": "Andra sidan å", "turned": "x"},
        "taken": {"job": other, "number": 1, "step": 1}, "replace": {"job": other, "number": 1, "step": 1, "replace": True}, "no job": {}, "bad number": {"job": groove, "number": -1},
        "bad turned": {"job": groove, "number": 1, "turned": "z"}, "text number": {"job": groove, "number": "5"}, "fixed place": {"job": nc_job(PROGRAMS["arcs"]), "number": 88, "step": 3, "name": "name"},
        "gap": {"job": other, "number": 88, "step": 6, "name": "late"}, "tool changes": {"job": nc_job(PROGRAMS["tool change"]), "number": 1, "name": "x"},
        "bad job": {"job": {"stock": 1}, "number": 1},
    }.items():
        step("series · " + title, "/api/series", data)
    for path in ("/api/series", "/api/series/1", "/api/series/1/1", "/api/series/1/2", "/api/series/88/3", "/api/series/88/4", "/api/series/a/b", "/api/series/1/2/3"):
        step("GET " + path, path)
    for title, s in {"step 2": {"number": 1, "step": 2, "name": "n", "turned": "x"}, "step 3": {"number": 1, "step": 3, "name": "n"}, "turned y": {"number": 1, "step": 2, "name": "n", "turned": "y"},
                     "step 7": {"number": 88, "step": 7, "name": "n"}, "bad": {"number": 1}, "text": "x"}.items():
        step("review in series · " + title, "/api/review", setup_job(series=s))
        step("stock in series · " + title, "/api/stock", {"job": setup_job(series=s)}, record=False)
    note("series files", files(ROOT / "out/series"))


def live(step):
    link = socket.create_connection(("127.0.0.1", PORT))
    link.settimeout(5)
    link.sendall(f"GET /api/live/stream HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\n\r\n".encode())
    head = b""
    while b"\r\n\r\n" not in head:
        head += link.recv(4096)
    first = setup_job(brief="Live å")
    step("live · publish", "/api/live", {"origin": "mcp", "job": first, "source": "G21\n", "status": "BLOCKED", "report": {"status": "BLOCKED"}, "note": "n"})
    step("live · no job", "/api/live", {"source": "x"})
    step("live · no source", "/api/live", {"job": {"brief": "x"}})
    step("live · minimal", "/api/live", {"job": first, "source": "G21 G90\nM30\n"})
    step("live · state", "/api/live")
    got = head.split(b"\r\n\r\n", 1)[1]
    end = time.monotonic() + 5
    while got.count(b"\n\n") < 2 and time.monotonic() < end:
        got += link.recv(65536)
    link.close()
    text = head.split(b"\r\n\r\n")[0].decode().split("\r\n")
    note("live · stream", {"status": text[0], "headers": sorted(l for l in text[1:] if not l.startswith(("Date", "Server"))),
                           "events": [json.loads(e.removeprefix(b"data: ")) for e in got.split(b"\n\n") if e]})
    me = {"session": "s1", "client": "Parity", "version": "1", "host": "h", "root": "/x"}
    for title, data in {"hello": {**me, "event": "hello"}, "call": {**me, "event": "call", "tool": "run_job", "status": "BLOCKED", "title": "t", "detail": "d", "ok": True, "ms": 5},
                        "failed call": {**me, "event": "call", "tool": "x" * 100, "detail": "y" * 900, "ok": False, "ms": 5.5}, "heartbeat": {**me, "event": "heartbeat"},
                        "no session": {"event": "hello"}, "unknown event": {**me, "event": "x"}, "bye": {**me, "event": "bye"}, "late call": {"session": "s2", "event": "call"}}.items():
        step("mcp feed · " + title, "/api/mcp", data)
    step("mcp feed", "/api/mcp")


def exports(step, good):
    step("export · setup", "/api/export", {"job": setup_job()}, record=False)
    step("export · toolbox", "/api/export", {"job": read("examples/toolbox.json")}, record=False)
    step("export · nc", "/api/export", {"nc": PROGRAMS["arcs"], "name": "Å part/1"}, record=False)
    for title, data in {"empty": {}, "both": {"job": setup_job(), "nc": "G21\nM30"}, "nc number": {"nc": 5}, "blank nc": {"nc": " "}, "job text": {"job": "x"}, "bad job": {"job": {}}}.items():
        step("export · " + title, "/api/export", data)
    report = good["report"]
    ask = {"job": good["job"], "revision": report["revision"], "sha256": report["sha256"]}
    for title, data in {"incomplete": {}, "reviewed": ask, "other revision": {**ask, "revision": "x"}, "other digest": {**ask, "sha256": "x"}}.items():
        step("handoff · " + title, "/api/handoff", data)
    for title, data in {"empty": {}, "not confirmed": {**ask, "name": "part-a.nc"}, "unknown": {**ask, "name": "part-a.nc", "confirm": True}, "bad name": {**ask, "name": "../a.nc", "confirm": True}}.items():
        step("handoff send · " + title, "/api/handoff/send", data)
    handoffs(step)


def handoffs(step):
    """The complete made-up profile and jobs of the Python tests: these reach MANUAL REVIEW and the fake controller."""
    from tests.fake_controller import FakeController
    from tests.parts import PROFILE, job, plate, pocket, sheet
    saved = (ROOT / "machine.json").read_text()
    (ROOT / "machine.json").write_text(json.dumps(PROFILE))
    fake = FakeController(65535)
    fake.start()
    clamp = [[40, 25, 0, 60, 45, 15]]
    for title, part in {
        "pocket": job(shape=pocket()), "plate": plate(), "clamp in the pocket": job(shape=pocket(), fixtures=clamp), "sheet": job(shape=sheet()),
        "demo": job(shape=pocket(), brief="Demo part"), "synthetic": job(shape=pocket(), synthetic=True), "å": job(shape=pocket(), brief="Lådbotten å"),
        "nc": {**{k: v for k, v in job(shape=pocket()).items() if k != "shape"}, "source": PROGRAMS["arcs"]},
        "series": job(shape=pocket(), series={"number": 5, "step": 1, "name": "part"}),
    }.items():
        checked = step(f"complete profile · review {title}", "/api/review", part, record=False)
        r = checked["report"]
        ask = {"job": checked["job"], "revision": r["revision"], "sha256": hashlib.sha256(checked["source"].encode()).hexdigest()}
        if title != "nc":  # as the page sends it: the job without the generated text
            ask["job"] = {k: v for k, v in ask["job"].items() if k != "source"}
        made = step(f"complete profile · handoff {title}", "/api/handoff", ask, record=False)
        step(f"complete profile · export {title}", "/api/export", {"job": part}, record=False)
        step(f"complete profile · playbook {title}", "/api/playbook", {"job": part}, record=False)
        if not made or "name" not in made:
            continue
        send = {**ask, "name": made["name"], "confirm": True}
        folder = ROOT / "out/handoff" / made["name"][:-3]
        if title == "pocket":
            step("complete profile · send without controller", "/api/handoff/send", send, record=False)
            step("complete profile · connect", "/api/controller/connect", {"host": "127.0.0.1"}, record=False)
            step("complete profile · send other revision", "/api/handoff/send", {**send, "revision": "x"}, record=False)
            step("complete profile · send unconfirmed", "/api/handoff/send", {**send, "confirm": 1}, record=False)
        step(f"complete profile · send {title}", "/api/handoff/send", send, record=False)
        step(f"complete profile · kept {title}", "/api/controller/program/" + made["name"], record=False)
        nc = folder / made["name"]
        note(f"complete profile · files {title}", {k.replace(made["name"], "nc"): v for k, v in files(folder).items()})
        good = nc.read_bytes()
        nc.write_bytes(good + b" ")
        step(f"complete profile · send {title}, stored NC changed", "/api/handoff/send", send, record=False)
        nc.write_bytes(good)
        (ROOT / "machine.json").write_text(json.dumps({**PROFILE, "firmware": "5-Axis v9.99"}))
        step(f"complete profile · send {title}, other profile", "/api/handoff/send", send, record=False)
        (ROOT / "machine.json").write_text(json.dumps(PROFILE))
    step("complete profile · disconnect", "/api/controller/disconnect", {}, record=False)
    fake.close()
    note("handoff · received", [strip_name(p) for p in fake.uploads] + [c.hex() for c in fake.chunks])
    (ROOT / "machine.json").write_text(saved)


def strip_name(packet):
    """A start packet without its checksum and the random letters of the file name."""
    return re.sub(rb"part-[a-z0-9_]{8}", b"part-xxxxxxxx", packet[2:]).hex()


def controller(step):
    from tests.fake_controller import FakeController
    fake = FakeController(65535)
    fake.start()
    raw = base64.b64encode(PROGRAMS["arcs"].encode()).decode()
    step("controller · upload before connect", "/api/controller/upload", {"name": "a.nc", "content_b64": raw}, record=False)
    step("controller · other host", "/api/controller/connect", {"host": "127.0.0.2"}, record=False)
    step("controller · connect", "/api/controller/connect", {"host": "127.0.0.1"}, record=False)
    step("controller · status", "/api/controller/status", record=False)
    step("controller", "/api/controller", record=False)
    step("controller · tools", "/api/controller/tools", record=False)
    for title, data in {"good": {"name": "a.nc", "content_b64": raw}, "text": {"name": "b.nc", "content": "G21\nM30\n"}, "bad name": {"name": "../a.exe", "content": "x"}, "nothing": {"name": "a.nc"}}.items():
        step("controller · upload " + title, "/api/controller/upload", data, record=False)
    step("controller · keep program", "/api/controller/program", {"name": "kept.nc", "content": "G21\nM30\n", "job": setup_job()}, record=False)
    for name in ("a.nc", "kept.nc", "none.nc", "..%2fx"):
        step("controller · program " + name, "/api/controller/program/" + name, record=False)
    step("controller · disconnect", "/api/controller/disconnect", {}, record=False)
    step("controller · status after", "/api/controller/status", record=False)
    note("controller · received", [p.hex() for p in fake.uploads] + [c.hex() for c in fake.chunks])
    fake.close()
    step("cameras · no network", "/api/cameras", record=False)
    step("cameras · bad address", "/api/cameras", {"url": "x"}, record=False)
    step("probe · csv", "/api/probe", {"name": "p.csv", "text": "x,y,z\n0,0,-1.5\n10,0,-1.4\n0,10,-1.6\n"})
    step("probe · nothing", "/api/probe", {})
    step("probe · base64", "/api/probe", {"name": "p.txt", "content_b64": base64.b64encode(b"X1 Y2 Z3\nX4 Y5 Z6\n").decode()})


def validation(step):
    def wait(id_):
        while True:
            link = http.client.HTTPConnection("127.0.0.1", PORT, timeout=60)
            link.request("GET", "/api/validate/" + id_)
            got = json.loads(link.getresponse().read())
            if got.get("state") not in ("queued", "running"):
                return got
            time.sleep(.2)
    timing = dict(allow=r"^\.body\.(state|progress(\..*)?|ahead|result)$|\.stats\.(phases\.|peak_mb)", why="depends on when the job is asked for")
    for title, data in {
        "empty": {}, "no job": {"nc": PROGRAMS["arcs"]}, "arcs": {"nc": PROGRAMS["arcs"], "job": nc_job(PROGRAMS["arcs"])},
        "rapid": {"nc": PROGRAMS["rapid in stock"], "job": nc_job(PROGRAMS["rapid in stock"])}, "rotary": {"nc": PROGRAMS["rotary"], "job": nc_job(PROGRAMS["rotary"])},
        "two tools": {"nc": PROGRAMS["tool change"], "job": nc_job(PROGRAMS["tool change"], tools=[{**setup_job()["tool"], "number": 1}, {**setup_job()["tool"], "number": 2}])},
        "bad options": {"nc": PROGRAMS["arcs"], "job": nc_job(PROGRAMS["arcs"]), "options": {"nope": 1}}, "options": {"nc": PROGRAMS["arcs"], "job": nc_job(PROGRAMS["arcs"]), "options": {"collision": True, "time": True}},
        "nc number": {"nc": 5},
    }.items():
        begun = step("validate · " + title, "/api/validate", data, record=False, **timing)
        if begun and begun.get("id"):
            at = time.monotonic()
            note(f"validate · {title} · result", wait(begun["id"]), at, allow=r"\.stats\.(phases\.|peak_mb)", why="time used")
            # A check that failed is started again.
            step(f"validate · {title} · again", "/api/validate", data, record=False, **timing)
    step("validate · cancel unknown", "/api/validate/x/cancel", {}, record=False)


def database():
    con = sqlite3.connect(ROOT / "out/workshop.sqlite")
    tables = {name: sql for name, sql in con.execute("SELECT name, sql FROM sqlite_master ORDER BY name")}
    rows_ = {t: [list(r) for r in con.execute(f"SELECT * FROM {t} ORDER BY 1, 2")] for t in ("items", "evidence")}
    note("database", {"tables": tables, "rows": rows_, "check": con.execute("PRAGMA integrity_check").fetchone()[0]})
    con.close()


def run_http():
    good = None
    static(http_step)
    reads(http_step)
    good = reviews(http_step)
    storage(http_step)
    live(http_step)
    exports(http_step, good)
    controller(http_step)
    database()


def run_validate():
    validation(http_step)


def run_mcp():
    process = subprocess.Popen([PROGRAM, "mcp"], cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    count = 0

    def send(name, message, allow=None, why=None, headed=False):
        begun = time.monotonic()
        raw = message if isinstance(message, bytes) else json.dumps(message).encode()
        process.stdin.write(b"Content-Length: %d\r\n\r\n%s" % (len(raw), raw) if headed else raw + b"\n")
        process.stdin.flush()
        if not isinstance(message, bytes) and isinstance(message, dict) and "id" not in message:
            return None
        got = json.loads(process.stdout.readline())
        text = None
        if "content" in (got.get("result") or {}):
            text = got["result"]["content"][0]["text"]
            got["result"]["content"][0]["text"] = text = json.loads(text)
        note("mcp · " + name, got, begun, allow=allow, why=why)
        return text

    def call(name, arguments=None, title="", **more):
        nonlocal count
        count += 1
        return send(f"{name} {title}", {"jsonrpc": "2.0", "id": count, "method": "tools/call", "params": {"name": name, "arguments": arguments}}, **more)

    send("before start", {"jsonrpc": "2.0", "id": 0, "method": "ping"})
    send("initialize", {"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {"protocolVersion": "2025-03-26", "clientInfo": {"name": "parity", "version": "1"}}})
    send("initialized", {"jsonrpc": "2.0", "method": "notifications/initialized"})
    send("tools/list", {"jsonrpc": "2.0", "id": 1, "method": "tools/list"})
    send("headed", {"jsonrpc": "2.0", "id": 2, "method": "ping"}, headed=True)
    send("unknown method", {"jsonrpc": "2.0", "id": 3, "method": "nope"})
    send("not JSON", b"{", allow=r"message$", why="wording of a JSON syntax error")
    setup_ = setup_job()
    clean_setup = {k: v for k, v in setup_.items() if k != "rectangle"}
    tool = {**setup_["tool"], "number": "M1", "revision": "A"}
    rapid = PROGRAMS["rapid in stock"]
    shape = {"kind": "pocket", "x": 20, "y": 15, "width": 30, "height": 20, "depth": 3, "stepdown": 1, "stepover": 2, "radius": 3, "clearance": 5, "rpm": 8000, "feed": 300, "plunge": 90}
    timing = dict(allow=r"\.stats\.(phases\.|peak_mb)", why="time used")
    for name, arguments in [
        ("status", {}), ("profile", {}), ("list_tools", {}), ("save_tool", {"tool": tool}), ("save_tool", {"tool": tool}), ("save_tool", {"tool": {**tool, "revision": ""}}), ("save_tool", {}),
        ("save_tool", {"tool": {**tool, "number": 5}, "name": "Other"}), ("list_tools", {}), ("read_tool", {"number": "M1"}), ("read_tool", {"number": 5}), ("read_tool", {"name": tool["name"]}), ("read_tool", {"id": 1}), ("read_tool", {}), ("read_tool", {"number": "zz"}),
        ("read_doc", {"path": "docs/workshop.md"}), ("read_doc", {"path": "/machine.json"}), ("read_doc", {"path": "private/x"}), ("read_doc", {}),
        ("lua_events", {}), ("lua_check", {"source": "local a = 1"}), ("lua_check", {"source": "local = ("}), ("lua_check", {}), ("draft_lua_app", {"synthetic": True}), ("draft_lua_app", {}), ("draft_lua_app", {"kind": "status"}),
        ("generate_model", {"synthetic": True}), ("generate_model", {"stock": [0, 0, -12.5, 80, 55, 0], "name": "my part"}), ("generate_model", {"stock": [0, 0, 1]}), ("generate_model", {"stock": [0, 0, 0, 1, 1, 1]}), ("generate_model", {}),
        ("submit_model", {"stl": "solid a\nfacet normal 0 0 0\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 2.5\nendloop\nendfacet\nendsolid a\n"}), ("submit_model", {"stl": "x"}), ("submit_model", {"path": "../x.stl"}), ("submit_model", {"path": "private/x.stl"}), ("submit_model", {"path": "machine.json"}), ("submit_model", {}),
        ("intake_brief", {"brief": "centered 40x30 pocket 4 mm deep in 100x70x10 aluminium, 6 mm cutter"}), ("intake_brief", {"brief": "Gör en ficka 40x30, 4 mm djup, i en furuskiva 200x100x18"}), ("intake_brief", {"brief": ""}), ("intake_brief", {"brief": "32 mm hole", "job": clean_setup, "history": [{"role": "user", "text": "plate 80x55x12"}]}),
        ("draft_nc", {"synthetic": True}), ("draft_nc", {"job": setup_}), ("draft_nc", {"job": setup_, "generator": "lua"}), ("draft_nc", {"job": {**clean_setup, "shape": shape}}), ("draft_nc", {"job": {**clean_setup, "shape": shape}, "generator": "lua"}), ("draft_nc", {}), ("draft_nc", {"job": clean_setup}), ("draft_nc", {"job": {**clean_setup, "source": rapid}}), ("draft_nc", {"job": read("examples/toolbox.json")}),
        ("review_nc", {"source": rapid, "job": setup_}), ("review_nc", {"source": rapid, "synthetic": True}), ("review_nc", {"source": rapid}), ("review_nc", {}), ("review_nc", {"source": rapid, "job": {"brief": "x"}}), ("review_nc", {"source": PROGRAMS["rotary"], "job": setup_}),
        ("review_nc", {"source": PROGRAMS["tool change"], "job": {**clean_setup, "tools": [{**tool, "number": 1}, {**tool, "number": 2}]}}),
        ("lint_nc", {"source": PROGRAMS["unknown words"]}), ("lint_nc", {"source": PROGRAMS["arcs"], "synthetic": True}), ("lint_nc", {}),
        ("simulate_job", {"synthetic": True}), ("simulate_job", {"source": PROGRAMS["arcs"], "job": setup_}), ("simulate_job", {"job": {"brief": "x"}}),
        ("run_job", {"synthetic": True}), ("run_job", {"synthetic": True, "preview": False, "generator": "lua"}), ("run_job", {"brief": "Plan a groove in a plate.", "preview": False}), ("run_job", {"brief": "Here is my finished job", "job": setup_}),
        ("run_job", {"brief": "centered 40x30 pocket 4 mm deep", "job": {**clean_setup, "material": "aluminium", "stock": [0, 0, -10, 100, 70, 0], "fixtures": []}}),
        ("run_job", {"brief": "100x70x10 plate with a centered 40x30 pocket 4 mm deep", "job": {**clean_setup, "stock": [0, 0, -12, 100, 70, 0]}}),
        ("run_job", {"brief": "two 120x80 brackets nested on 300x120x9, 0.5 mm breakthrough, 4 mm cutter", "synthetic": True}), ("run_job", {"brief": "32 mm round pocket in 80x80x12", "synthetic": True}),
        ("run_job", {"job": setup_job(fixtures=[[25, 5, 0, 30, 18, 4]])}), ("run_job", {"job": setup_job(fixtures=[[25, 5, 0, 30, 18, 12]])}), ("run_job", {"job": {**clean_setup, "source": rapid}}), ("run_job", {"job": setup_, "generate_model": True, "preview": False}), ("run_job", {}), ("run_job", {"job": read("examples/toolbox.json"), "preview": False}),
        ("preview_live", {"job": setup_}), ("preview_live", {"job": {**clean_setup, "source": rapid}}), ("preview_live", {"job": setup_, "source": "G21\nM30"}), ("preview_live", {}),
        ("job_series", {}), ("job_series", {"job": setup_, "name": "Groove"}), ("job_series", {"job": setup_job(rectangle={**setup_["rectangle"], "x": 20}), "number": 1, "name": "Second"}), ("job_series", {}),
        ("draft_nc", {"job": setup_job(series={"number": 1, "step": 2, "name": "s"})}), ("draft_nc", {"job": setup_job(series={"number": 9, "step": 2, "name": "s"})}),
        ("run_model", {}), ("run_model", {"plan": 5}), ("model_status", {"id": "none"}), ("model_status", {}), ("model_status", {"id": "../x"}),
        ("render_tests", {"cases": ["nope"]}), ("controller_status", {}), ("controller_tools", {}), ("controller_disconnect", {}), ("nope", {}), ("status", None),
    ]:
        call(name, arguments, title=json.dumps(arguments, ensure_ascii=False)[:70], **timing)
    time.sleep(1)  # calls are reported to the page beside the answers
    http_step("mcp · what the page shows", "/api/mcp", record=False)
    http_step("mcp · live", "/api/live", record=False)
    process.stdin.close()
    process.wait(20)
    http_step("mcp · after the end", "/api/mcp", record=False)


def run_tools():
    """The tools that start other programs: node, a browser and the model loop."""
    def call(title, name, arguments, **more):
        begun = time.monotonic()
        done = subprocess.run([PROGRAM, "mcp", "--call", name, json.dumps(arguments)],
                              cwd=ROOT, capture_output=True, text=True)
        answer = json.loads(done.stdout) if done.returncode == 0 and done.stdout else {"code": done.returncode, "error": done.stderr[-400:]}
        note("tool · " + title, answer, begun, **more)
        return answer

    call("render tests", "render_tests", {})
    call("render tests again", "render_tests", {"cases": ["groove", "sector"]})
    http_step("tool · latest render", "/api/render/latest")
    latest = json.loads((ROOT / "out/render/latest.json").read_text())
    http_step("tool · render case", f"/api/render/{latest['run']}/groove", record=False)
    shot = call("screenshot", "screenshot_preview", {"job": setup_job(), "preview": True}, allow=r"\.bytes$", why="size of the picture")
    note("tool · picture", {"png": shot.get("screenshot") and (ROOT / shot["screenshot"]).read_bytes()[:4].hex(), "large": shot.get("bytes", 0) > 20000,
                            "svg": shot.get("preview_svg") and shorten((ROOT / shot["preview_svg"]).read_bytes())})
    # A loop that ends at once: starting, following and reading it is what the backend does.
    plan = {"part": {"name": "Parity 1"}, "mode": "rotary", "stock": [0, 0, 0, 1, 1, 1], "tolerance_mm": 0.2, "tools": []}
    started = call("model start", "run_model", {"plan": plan})
    if started.get("id"):
        for _ in range(100):
            pid = int((ROOT / "out/loop" / started["id"] / "run.pid").read_text())
            if not Path(f"/proc/{pid}/cmdline").exists() or b"model_loop" not in Path(f"/proc/{pid}/cmdline").read_bytes():
                break
            time.sleep(.2)
        call("model status", "model_status", {"id": started["id"]})
        log = (ROOT / "out/loop" / started["id"] / "run.log").read_text()
        # Python names the type of the error first.
        note("tool · model log", re.sub(r"^(\w+Error: |millroom · )", "", (log.strip().splitlines() or [""])[-1]))
    done = ROOT / "out/loop/Done1"
    done.mkdir(parents=True)
    (done / "state.json").write_text(json.dumps({"done": True, "status": "done", "rounds": [{"round": i, "findings": 9 - i, "deviation_mm": .1, "kept": True} for i in range(10)]}))
    (done / "result.json").write_text(json.dumps({"answer": "NEEDS DECISION", "reason": "x", "best_round": 2, "questions": [{"id": "deviation"}]}))
    call("model finished", "model_status", {"id": "Done 1"})
    call("model stop", "model_status", {"id": "Done1", "stop": True})
    note("tool · stop file", (done / "STOP").read_text())


def run_cli():
    env = {**os.environ}
    setup_file = ROOT / "examples/setup.json"
    (ROOT / "out/cli").mkdir(parents=True)
    nc = ROOT / "out/cli/part.nc"
    nc.write_text(PROGRAMS["arcs"])
    (ROOT / "out/cli/å b.nc").write_text(PROGRAMS["rapid in stock"])
    (ROOT / "private").mkdir(exist_ok=True)
    (ROOT / "private/secret.nc").write_text(PROGRAMS["arcs"])

    def go(name, args, stdin=b"", folder=None, **more):
        begun = time.monotonic()
        done = subprocess.run([PROGRAM, *args], cwd=ROOT, env=env, input=stdin, capture_output=True)
        text = done.stdout.decode()
        try:
            text = json.loads(text)
        except ValueError:
            pass
        answer = {"code": done.returncode, "stdout": text}
        if folder:
            answer["files"] = files(ROOT / folder) if (ROOT / folder).is_dir() else None
        note("cli · " + name, answer, begun, **more)

    go("review", ["review"], setup_file.read_bytes())
    for name in ("rectangle", "pocket", "circle"):
        go(f"mill draft {name}", ["mill", "draft", f"examples/{name}.json", "--out", f"out/cli/{name}"], folder=f"out/cli/{name}")
    go("mill review", ["mill", "review", str(nc), "--out", "out/cli/r1"], folder="out/cli/r1")
    go("mill review into an old folder", ["mill", "review", str(nc), "--out", "out/cli/r1"])
    for title, given in {"nc": ["--nc", str(nc)], "job": ["--job", "examples/setup.json"], "both": ["--nc", str(nc), "--job", "examples/setup.json"], "nothing": []}.items():
        out = [] if title == "nothing" else ["--out", f"out/cli/hook-{title}"]
        go(f"job hook {title}", ["job-hook", *given, *out], folder=f"out/cli/hook-{title}", allow=r"\.stats\.(phases\.|peak_mb)", why="time used")
    go("playbook", ["playbook", "--out", "out/cli/book"], folder="out/cli/book")
    go("cad detect", ["cad", "detect"])
    go("lua check", ["lua-check", "examples/status.lua"])
    go("lua events", ["lua-check", "--events"])
    go("mcp list", ["mcp", "--list"])
    go("mcp call", ["mcp", "--call", "draft_nc", '{"synthetic": true}'], allow=r"\.stats\.(phases\.|peak_mb)", why="time used")
    for title, payload in {
        "edit": {"tool_name": "Write", "tool_input": {"file_path": str(nc)}}, "edit again": {"tool_name": "Write", "tool_input": {"file_path": str(nc)}}, "nothing": {"tool_input": {"file_path": "docs/workshop.md"}},
        "private": {"tool_input": {"file_path": "private/secret.nc"}}, "outside": {"tool_input": {"file_path": "/etc/x.nc"}}, "command": {"tool_input": {"command": "scripts/millroom mill draft x.json --out out/cli/pocket"}},
        "missing file": {"file_path": "out/none.nc"},
    }.items():
        go("agent hook · " + title, ["agent-hook"], json.dumps(payload).encode())
    go("agent hook · empty", ["agent-hook"])
    go("agent hook · text", ["agent-hook"], b"wrote out/cli/part.nc")


def main():
    global COPY, ANSWERS, PROGRAM
    COPY, ANSWERS, PROGRAM, *GROUPS = sys.argv[1:]
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    setup()
    server = subprocess.Popen([PROGRAM, "serve", "--port", str(PORT)], cwd=ROOT,
                              stdout=open(ANSWERS + ".log", "wb"), stderr=subprocess.STDOUT)
    try:
        for _ in range(200):
            try:
                socket.create_connection(("127.0.0.1", PORT)).close()
                break
            except OSError:
                time.sleep(.05)
        for group in GROUPS:
            {"http": run_http, "validate": run_validate, "mcp": run_mcp, "cli": run_cli, "tools": run_tools}[group]()
    finally:
        server.send_signal(signal.SIGTERM)
        server.wait(20)
        Path(ANSWERS).write_text(json.dumps(rows))


if __name__ == "__main__":
    main()
