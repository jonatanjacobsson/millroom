"""Run by tests/test_link.py inside a sandbox without a network: MILLROOM ARCHIVE HOME. Millroom fetches MASSO's own
archive from a server on 127.0.0.1, checks it against the real checksum, and runs the real program."""
import json
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tests.core import Server, project  # noqa: E402
from tests.test_link import Maker, lives, until  # noqa: E402

subprocess.run(["ip", "link", "set", "lo", "up"], check=False)
_, _, archive, home = sys.argv
os.environ["TMPDIR"] = home
maker = Maker(Path(archive).read_bytes())
maker.raw = memoryview(maker.raw)  # cut in pieces without copies
known = {"version": "3.00", "url": f"http://127.0.0.1:{maker.server.server_port}/link.tar.gz", "size": 14094001,
         "sha256": "01ea2676e9fa0a242f7ec2f9abcfdccfb5b4b9782706caac90bb4e8e578565b7", "program": "MASSO-Link-3.00-Linux-x64/masso-link",
         "program_sha256": "6fe0dddd59be8495722aa4083b2e1a11f45f16e827aa1b0708490f041cf7bf21"}
release = Path(home, "release.json")
release.write_text(json.dumps(known))
server = Server(project(), env={"MILLROOM_LINK3_RELEASE": release})
settings = server.root / "out/masso-link/settings"


def link(path="", data=None):
    return server.api("/api/link" + path, data)


def pid():
    try:
        return json.loads((settings / "api.json").read_text())["pid"]
    except (OSError, ValueError):
        return None


begun = time.monotonic()
link("/choose", {"software": "v6"})
link("/fetch", {})
assert until(lambda: link()["phase"] == "running", 40), link()
print(f"From nothing to a running MASSO Link in {time.monotonic() - begun:.1f} s")
CODE = "Zq9#xW"
made = link("/machine", {"host": "192.0.2.7", "code": CODE})
assert made["machine"]["connection"] in ("offline", "connecting") and not made["session"]["connected"], made
said = until(lambda: (s := server.api("/api/controller"))["link"] and s)
print("MASSO Link", said["link"]["link"], "says", said["machine"]["connection"])
again = link("/machine", {"host": "192.0.2.8", "code": CODE})
assert [m["host"] for m in server.api("/api/controller/machines")["machines"]] == ["192.0.2.8"], again
assert not [f for f in Path(server.root, "out").rglob("*") if f.is_file() and CODE.encode() in f.read_bytes()]
first = pid()
os.kill(first, signal.SIGKILL)
assert until(lambda: pid() not in (None, first) and link()["phase"] == "running"), link()
print("Started again after a kill, with its machine:", server.api("/api/controller/machines")["machines"][0]["code_set"])
second = pid()
server.process.kill()
server.process.wait()
assert until(lambda: not lives(second)), "left behind"
print("Gone when Millroom was killed")
server.start()
assert until(lambda: link()["phase"] == "running"), link()
third, begun = pid(), time.monotonic()
server.stop()
assert not lives(third) and not (settings / "api.json").exists()
print(f"Stopped with Millroom in {time.monotonic() - begun:.1f} s")
