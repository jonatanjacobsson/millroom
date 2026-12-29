"""MASSO Link as a part of Millroom: fetched, checked, started, watched and stopped. The program and the place that it is
fetched from are made up. MILLROOM_LINK3_ARCHIVES=FOLDER with MASSO's own archives also tries the real Linux program, in
a sandbox without a network.
"""
import hashlib
import http.server
import io
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tarfile
import threading
import time
import unittest
from pathlib import Path

from tests.core import ROOT, SERVER, Server, environment, folder, project, run
from tests.fake_link3 import CODE

NAME = "MASSO-Link-0-Test/masso-link"
SCRIPT = f"#!{sys.executable}\nimport runpy, sys\nsys.argv[0] = 'masso-link'\nrunpy.run_path({str(ROOT / 'tests/fake_masso_link.py')!r}, run_name='__main__')\n".encode()


def archive(program=SCRIPT, name=NAME, link=False):
    made = io.BytesIO()
    with tarfile.open(fileobj=made, mode="w:gz", format=tarfile.USTAR_FORMAT) as tar:
        for path, raw in ((name, program), (str(Path(NAME).with_name("NOTICES.txt")), b"x" * 700)):
            row = tarfile.TarInfo(path)
            row.size, row.mode = len(raw), 0o755 if raw is program else 0o644
            tar.addfile(row, io.BytesIO(raw))
        if link:
            row = tarfile.TarInfo("link")
            row.type, row.linkname = tarfile.SYMTYPE, "/etc/passwd"
            tar.addfile(row)
    return made.getvalue()


def until(ask, seconds=12):
    end = time.monotonic() + seconds
    while not (got := ask()) and time.monotonic() < end:
        time.sleep(0.05)
    return got


def lives(pid):
    try:
        return Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0] != "Z"
    except OSError:
        return False


class Maker:
    """Stands in for MASSO's download page."""

    def __init__(self, raw):
        self.raw, self.cut, self.slow, self.status, self.asked = raw, None, 0, 200, 0
        own = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_GET(self):
                own.asked += 1
                self.send_response(own.status)
                self.send_header("Content-Length", str(len(own.raw)))
                self.end_headers()
                try:
                    for i in range(0, len(own.raw[: own.cut]), 200):
                        self.wfile.write(own.raw[: own.cut][i:i + 200])
                        time.sleep(own.slow)
                except OSError:
                    pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def release(self, **other):
        file = folder() / "release.json"
        file.write_text(json.dumps({"version": "0", "url": f"http://127.0.0.1:{self.server.server_port}/link.tar.gz", "size": len(self.raw),
                                    "sha256": hashlib.sha256(self.raw).hexdigest(), "program": NAME, "program_sha256": hashlib.sha256(SCRIPT).hexdigest(), **other}))
        return file

    def stop(self):
        self.server.shutdown()
        self.server.server_close()


@unittest.skipUnless(sys.platform == "linux", "looks in /proc")
class Case(unittest.TestCase):
    raw = archive()

    def setUp(self):
        self.maker = Maker(self.raw)
        self.addCleanup(self.maker.stop)
        self.root = project()
        self.settings = self.root / "out/masso-link/settings"
        self.env = {"MILLROOM_LINK3_RELEASE": self.maker.release(), "MILLROOM_MCP_TOKEN": "not-for-others-" * 3}
        self.open()

    def open(self):
        self.server = Server(self.root, env=self.env)
        self.addCleanup(self.server.stop)

    def link(self, path="", data=None):
        return self.server.api("/api/link" + path, data)

    def phase(self, *wanted, seconds=12):
        got = until(lambda: (s := self.link())["phase"] in wanted and s, seconds)
        self.assertTrue(got, self.link())
        return got

    def fetched(self):
        self.link("/choose", {"software": "v6"})
        self.link("/fetch", {})
        return self.phase("running")

    def how(self, word):
        self.settings.mkdir(parents=True, exist_ok=True)
        (self.settings / "how").write_text(word)

    def pids(self):
        return [int(line.split()[0]) for line in (self.settings / "starts").read_text().splitlines()]


class FromNothing(Case):
    def test_from_nothing_to_a_connected_machine(self):
        got = self.link()
        self.assertEqual((got["software"], got["phase"], got["fixed"], self.maker.asked), (None, "off", False, 0))
        self.assertNotIn("backend", self.server.api("/api/controller/status"))
        got = self.link("/choose", {"software": "v6"})
        self.assertEqual((got["phase"], got["offer"]["bytes"], self.maker.asked), ("none", len(self.raw), 0), "nothing is fetched before the button")
        self.fetched()
        self.assertEqual(self.server.api("/api/controller")["backend"], "link3")
        for code, connection in (("wrong1", "pin_required"), (CODE, "connected")):
            made = self.link("/machine", {"host": "192.168.1.60", "code": code})
            self.assertNotIn(code, json.dumps(made))
            self.assertEqual(made["machine"]["connection"], connection)
        self.assertTrue(made["session"]["connected"])
        # A new address is the same machine, not a second one.
        self.link("/machine", {"host": "192.168.1.61", "code": CODE})
        rows = self.server.api("/api/controller/machines")["machines"]
        self.assertEqual([(m["name"], m["host"]) for m in rows], [("192.168.1.61", "192.168.1.61")])
        for file in (f for f in self.root.joinpath("out").rglob("*") if f.is_file()):
            self.assertNotIn(CODE.encode(), file.read_bytes(), file)
        self.assertEqual(self.settings.stat().st_mode & 0o777, 0o700)
        self.assertEqual((self.settings / "starts").read_text().split()[1:], [], "the server's settings and tokens are its own")

    def test_the_choice_lasts_and_nothing_is_fetched_twice(self):
        self.fetched()
        self.server.stop()
        self.open()
        self.phase("running")
        self.assertEqual((len(self.pids()), self.maker.asked), (2, 1))
        got = self.link("/choose", {"software": "v5"})
        self.assertEqual((got["software"], got["phase"]), ("v5", "off"))
        self.assertFalse(any(map(lives, self.pids())))
        self.assertNotIn("backend", self.server.api("/api/controller/status"))

    def test_what_is_refused(self):
        for path, data, words in (("/fetch", {}, "Choose software V6"), ("/choose", {"software": "V6"}, "v5 or v6"), ("/machine", {}, "Choose software V6")):
            with self.assertRaisesRegex(ValueError, words):
                self.link(path, data)
        self.fetched()
        for data, words in (({}, "address"), ({"host": "cnc", "code": CODE}, "four numbers"), ({"host": "192.168.1.60"}, "access code"), ({"host": "192.168.1.60", "code": "too long"}, "6 characters")):
            with self.assertRaisesRegex(ValueError, words):
                self.link("/machine", data)


class Broken(Case):
    def bad(self, code):
        self.link("/choose", {"software": "v6"})
        self.link("/fetch", {})
        got = until(lambda: (s := self.link())["phase"] == "none" and s["trouble"] and s)
        self.assertEqual(got["trouble"]["code"], code, got)
        self.assertEqual([p.name for p in (self.root / "out/masso-link").glob("program/*")], [])
        return got

    def test_a_wrong_checksum_installs_nothing_and_can_be_tried_again(self):
        right, self.maker.raw = self.raw, bytes([self.raw[0]]) + bytes(len(self.raw) - 1)
        self.bad("wrong_file")
        self.maker.raw = right + b"more"
        self.bad("wrong_file")
        self.maker.raw = right
        self.link("/fetch", {})
        self.phase("running")

    def test_a_download_that_breaks(self):
        self.maker.cut = len(self.raw) // 2
        self.bad("cut_short")
        self.maker.status = 404
        self.bad("no_download")
        self.maker.stop()
        self.bad("no_download")

    def test_a_download_can_be_stopped(self):
        self.maker.slow = 0.3
        self.link("/choose", {"software": "v6"})
        self.link("/fetch", {})
        self.assertTrue(until(lambda: self.link()["percent"]))
        self.assertEqual(self.link("/cancel", {})["phase"], "none")
        time.sleep(1)
        self.assertEqual((self.link()["phase"], self.link()["trouble"]), ("none", None))

    def test_a_program_that_was_changed_does_not_run(self):
        self.fetched()
        self.server.stop()
        program = self.root / "out/masso-link/program/0" / NAME
        program.write_bytes(SCRIPT + b"\n")
        self.open()
        self.assertEqual(self.phase("failed")["trouble"]["code"], "changed")
        self.link("/fetch", {"again": True})
        self.phase("running")


class Names(unittest.TestCase):
    def test_archives_that_would_leave_the_folder(self):
        for raw in (archive(name="../../evil"), archive(link=True)):
            maker, root = Maker(raw), project()
            self.addCleanup(maker.stop)
            server = Server(root, env={"MILLROOM_LINK3_RELEASE": maker.release()})
            self.addCleanup(server.stop)
            server.api("/api/link/choose", {"software": "v6"})
            server.api("/api/link/fetch", {})
            got = until(lambda: server.api("/api/link")["trouble"])
            self.assertEqual(got["code"], "wrong_file")
            self.assertEqual(list(root.rglob("evil")), [])


class Process(Case):
    def test_a_crash_is_followed_by_a_new_start(self):
        self.fetched()
        os.kill(self.pids()[0], signal.SIGKILL)
        self.assertTrue(until(lambda: len(self.pids()) == 2))
        self.phase("running")
        self.assertTrue(self.server.api("/api/controller/machines") == {"machines": []})

    def test_one_that_never_starts_says_why_and_is_tried_again(self):
        self.how("crash")
        self.link("/choose", {"software": "v6"})
        self.link("/fetch", {})
        got = self.phase("failed")
        self.assertEqual(got["trouble"], {"code": "start", "text": "made up: the settings are broken"})
        self.how("")
        self.link("/start", {})
        self.phase("running", seconds=3)

    def test_the_port_is_not_up_yet(self):
        self.how("slow")
        self.link("/choose", {"software": "v6"})
        self.link("/fetch", {})
        self.phase("starting")
        # Giving the code waits for it instead of failing.
        self.assertEqual(self.link("/machine", {"host": "192.168.1.60", "code": CODE})["machine"]["connection"], "connected")
        self.assertEqual(len(self.pids()), 1)

    def test_disconnect_leaves_the_machine_to_others(self):
        self.fetched()
        self.link("/machine", {"host": "192.168.1.60", "code": CODE})
        self.assertFalse(self.server.api("/api/controller/disconnect", {})["connected"])
        self.assertEqual((self.link()["phase"], any(map(lives, self.pids()))), ("paused", False))
        (self.settings / "known").touch()
        self.assertTrue(self.server.api("/api/controller/connect", {})["connected"])

    def test_nothing_is_left_when_millroom_ends(self):
        for how, stop in (("", signal.SIGTERM), ("", signal.SIGINT), ("", signal.SIGKILL), ("stubborn", signal.SIGKILL), ("stubborn", signal.SIGTERM)):
            with self.subTest(how=how, stop=stop):
                self.how(how)
                self.fetched() if not (self.root / "out/masso-link/program").exists() else self.phase("running")
                pid = self.pids()[-1]
                self.assertTrue(lives(pid))
                self.server.process.send_signal(stop)
                self.server.process.wait(20)
                self.assertTrue(until(lambda: not lives(pid), 8), "left behind")
                self.how("")
                self.open()

    def test_one_that_runs_already_is_used_and_not_doubled(self):
        self.fetched()
        other = Server(self.root, env=self.env)
        self.addCleanup(other.stop)
        self.assertTrue(until(lambda: other.api("/api/link")["phase"] == "running"))
        self.assertEqual(len(self.pids()), 1)


class Settings(Case):
    def test_an_installed_copy_only_when_it_is_the_known_one(self):
        self.link("/choose", {"software": "v6"})
        place = folder()
        with self.assertRaisesRegex(ValueError, "There is no masso-link"):
            self.link("/use", {"path": str(place)})
        (place / "masso-link").write_bytes(b"#!/bin/sh\ntouch /tmp/no\n")
        (place / "masso-link").chmod(0o755)
        with self.assertRaisesRegex(ValueError, "another version"):
            self.link("/use", {"path": str(place)})
        (place / "masso-link").write_bytes(SCRIPT)
        self.link("/use", {"path": str(place)})
        self.assertEqual((self.phase("running")["program"], self.maker.asked), (str(place / "masso-link"), 0))

    def test_the_server_can_decide_and_name_the_program(self):
        self.server.stop()
        place = folder() / "masso-link"
        place.write_bytes(SCRIPT + b"# newer\n")
        place.chmod(0o755)
        self.env = {**self.env, "MILLROOM_CONTROLLER": "link3", "MILLROOM_LINK3_PROGRAM": place}
        self.open()
        self.assertTrue(self.phase("running")["fixed"])
        with self.assertRaisesRegex(ValueError, "settings of this server decide"):
            self.link("/choose", {"software": "v5"})
        done = run("link3", "add", "--ip", "192.168.1.60", root=self.root, stdin=CODE + "\n")
        self.assertEqual((done.returncode, json.loads(done.stdout)["connection"]), (0, "connected"), done.stderr)

    def test_commands_and_agents_never_start_it(self):
        self.fetched()
        self.server.stop()
        run("mcp", "--call", "status", root=self.root)
        self.assertEqual(len(self.pids()), 1)


ARCHIVES = os.environ.get("MILLROOM_LINK3_ARCHIVES")
REAL = "MASSO-Link-3.00-Linux-x64.tar.gz"


@unittest.skipUnless(ARCHIVES and shutil.which("bwrap"), "needs MILLROOM_LINK3_ARCHIVES and bwrap")
class Real(unittest.TestCase):
    def test_masso_link_3_without_a_network(self):
        """Millroom and MASSO's own program, with nothing but 127.0.0.1 inside the sandbox. The archive comes from there too."""
        home, inner = folder(), Path(__file__).with_name("real_link.py")
        done = subprocess.run(["bwrap", "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--bind", str(home), str(home),
                               "--ro-bind", str(Path(ARCHIVES).resolve()), "/tmp/archives", "--unshare-net", "--unshare-pid", "--die-with-parent",
                               sys.executable, str(inner), str(SERVER), f"/tmp/archives/{REAL}", str(home)],
                              env=environment(home), capture_output=True, text=True, timeout=100, cwd=ROOT)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        print(done.stdout)


if __name__ == "__main__":
    unittest.main()
