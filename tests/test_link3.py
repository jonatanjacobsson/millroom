"""The controller through MASSO Link 3, against a made-up one. UDP stays the default."""
import json
import subprocess
import threading
import time
import unittest

from tests.core import ROOT, SERVER, Server, call_tool, environment, folder, project, read, run
from tests.fake_link3 import CODE, FIRMWARE, ID, IP, FakeLink3

PROGRAM = (ROOT / "examples/four-axis/timing.nc").read_text()


def until(ask, seconds=8):
    end = time.monotonic() + seconds
    while not (got := ask()) and time.monotonic() < end:
        time.sleep(0.05)
    return got


class Case(unittest.TestCase):
    def setUp(self):
        self.fake = FakeLink3(folder()).start()
        self.addCleanup(self.close)
        self.env = {"MILLROOM_CONTROLLER": "link3", "MILLROOM_LINK3_API": self.fake.file}
        self.server = Server(project({**read("machine.json"), "firmware": FIRMWARE}), env=self.env)
        self.addCleanup(self.server.stop)

    def close(self):
        if self.fake.server:
            self.fake.stop()

    def ask(self, path="", data=None):
        got = self.server.api("/api/controller" + path, data)
        self.assertNotIn(self.fake.token, json.dumps(got))
        self.assertNotIn(CODE, json.dumps(got))
        return got

    def connect(self):
        return self.ask("/connect", {})

    def refused(self, words, path, data=None):
        with self.assertRaisesRegex(ValueError, words) as caught:
            self.ask(path, data)
        self.assertNotIn(self.fake.token, str(caught.exception))

    def tool(self, name, arguments=None):
        return call_tool(name, arguments, root=self.server.root, env={"MILLROOM_URL": self.server.url})

    def rule(self, method, start, status, error, headers=(), times=1):
        self.fake.refuse.append([method, start, status, error, headers, times])


class Status(Case):
    def test_known_fields_keep_their_meaning_and_new_ones_are_added(self):
        self.fake.machine.update(state="running")
        got = self.connect()
        udp = Server(project()).api("/api/controller/status")
        self.assertEqual(set(udp) - set(got), set())
        self.assertEqual(set(got) - set(udp), {"backend", "link", "machine", "transfer", "events"})
        self.assertEqual((got["connected"], got["host"], got["serial"], got["firmware"]), (True, IP, "G3-12345", FIRMWARE))
        s = got["status"]
        self.assertEqual((s["active"], s["prompt"], s["progress"], s["file"], s["job_count"], s["clock_s"]), (2, 1, 42, "Plate 4 holes.nc", 12, 372 % 256))
        self.assertEqual((got["backend"], got["machine"]["tool_in_spindle"], got["machine"]["run_time_s"]), ("link3", 1, 372))

    def test_tool_change_and_alarm_are_told_and_kept_as_events(self):
        self.connect()
        self.assertTrue(until(lambda: self.fake.streams))
        self.fake.change(state="waiting", waiting={"reason": "tool_change"})
        self.assertTrue(until(lambda: self.ask()["machine"]["waiting"]))
        self.assertEqual(self.ask()["status"]["prompt"], 0)
        self.fake.change(state="alarm", waiting=None, alarm={"code": 3, "text": "Z motor alarm"})
        self.fake.tell("tools.changed", {"machine": ID, "revision": 5})
        self.fake.tell("tools.changed", {"machine": "b81e07d2c44a9f13", "revision": 6})
        until(lambda: len(self.ask()["events"]) == 3)
        got = self.ask()
        self.assertEqual([e["text"] for e in got["events"]], ["Waits for a tool change", "Alarm: Z motor alarm", "The tool table of the machine was changed"])
        self.assertEqual((got["machine"]["alarm"]["code"], got["status"]["active"]), (3, 0))

    def test_no_contact_is_said_in_words(self):
        for fields, words in [
            ({"connection": "offline"}, "off or not on the network"),
            ({"connection": "no_pin"}, "needs its access code"),
            ({"connection": "pin_required", "pinWaitSec": 30}, "wrong.*30 s"),
            ({"connection": "other_client", "holderIp": "192.168.1.9"}, "192.168.1.9"),
            ({"connection": "connecting"}, "is connecting"),
        ]:
            self.fake.machine.update(fields)
            got = self.connect()
            self.assertEqual((got["connected"], got["status"]), (False, None), fields)
            self.assertRegex(got["error"], words)
            self.refused(words, "/upload", {"name": "a.nc", "content": "G21\nM30\n"})
        self.assertEqual(self.fake.transfers, {})

    def test_a_restarted_link_has_a_new_port_and_token(self):
        self.connect()
        self.fake.restart()
        time.sleep(0.9)  # an answer is shared for 0.8 s
        self.assertTrue(self.ask()["connected"])

    def test_link_that_does_not_run(self):
        self.fake.stop(tidy=False)
        self.refused("nothing answers at the port", "/connect", {})
        self.fake.file.write_text('{"port": 1')
        self.refused("not complete", "/connect", {})
        self.fake.file.unlink()
        self.refused("not running on this computer · there is no", "/connect", {})
        self.assertIn("not running", self.ask("/status")["error"])
        self.fake.server = None

    def test_a_wrong_token_is_refused_without_showing_it(self):
        data = json.loads(self.fake.file.read_text())
        self.fake.file.write_text(json.dumps({**data, "token": "secretwrongtoken"}))
        with self.assertRaisesRegex(ValueError, "did not accept the token") as caught:
            self.ask("/connect", {})
        self.assertNotIn("secretwrongtoken", str(caught.exception.detail))

    def test_disconnect_stops_the_questions(self):
        self.connect()
        self.assertTrue(until(lambda: self.fake.streams))
        self.assertFalse(self.ask("/disconnect", {})["connected"])
        until(lambda: not self.fake.streams, 1)
        before = len(self.fake.asked)
        self.ask()
        time.sleep(0.5)
        self.assertEqual(len(self.fake.asked), before)

    def test_two_machines_are_never_guessed(self):
        self.fake.machines.append({**self.fake.machine, "id": "b81e07d2c44a9f13", "name": "Router 2", "ip": "192.168.1.51", "serial": 7})
        self.refused("several machines", "/connect", {})
        self.refused("has no machine 192.168.1.77", "/connect", {"host": "192.168.1.77"})
        self.assertEqual(self.ask("/connect", {"host": "192.168.1.51"})["machine"]["name"], "Router 2")


class Errors(Case):
    def test_too_many_questions_waits_as_long_as_asked(self):
        self.connect()
        self.rule("GET", f"/machines/{ID}/tools", 429, "too_many_requests", [("Retry-After", "1")])
        begun = time.monotonic()
        self.ask("/tools")
        self.assertGreater(time.monotonic() - begun, 0.95)

    def test_a_busy_answer_is_asked_again(self):
        self.connect()
        self.rule("GET", f"/machines/{ID}/screen", 503, "masso_busy", times=2)
        self.assertEqual(self.ask("/screen")["width"], 4)
        self.rule("GET", f"/machines/{ID}/screen", 503, "masso_busy", times=9)
        self.refused("busy. Try again", "/screen")

    def test_old_software_and_refusals(self):
        self.connect()
        for status, error, words in [(501, "firmware_too_old", "It needs V6"), (422, "not_supported", "It needs V6"),
                                     (409, "pin_required", "needs its access code"), (409, "not_connected", "off or not on")]:
            self.rule("GET", f"/machines/{ID}/screen", status, error)
            self.refused(words, "/screen")

    def test_a_queue_that_is_full_is_not_asked_twice(self):
        self.connect()
        self.rule("POST", f"/machines/{ID}/files", 429, "queue_full", times=9)
        self.refused("already wait", "/upload", {"name": "a.nc", "content": "G21\nM30\n"})
        self.assertEqual(len([a for a in self.fake.asked if a[0] == "POST"]), 1)


class Files(Case):
    def test_a_file_is_stored_with_progress_and_nothing_is_left_behind(self):
        self.connect()
        self.fake.steps = 8
        seen, done = [], []
        sender = threading.Thread(target=lambda: done.append(self.ask("/upload", {"name": "Plate.nc", "content": "G21\nM30\n"})))
        sender.start()
        while sender.is_alive():
            seen.append((self.ask("/status")["transfer"] or {}).get("percent"))
            time.sleep(0.1)
        sender.join()
        self.assertEqual(self.fake.stored, {"Plate.nc": b"G21\nM30\n"})
        self.assertGreater(len({p for p in seen if p}), 1)
        self.assertIsNone(self.ask()["transfer"])
        self.assertEqual([p for p in (self.server.root / "out").rglob("Plate.nc") if "outgoing" in str(p)], [])
        self.assertEqual(self.fake.asked[-1][0], "GET")
        (_, _, body), = [a for a in self.fake.asked if a[0] == "POST"]
        self.assertEqual(body["ifBusy"], "fail")

    def test_what_is_not_sent(self):
        good = {"name": "a.nc", "content": "G21\nM30\n"}
        self.connect()
        for state in ("running", "waiting"):
            self.fake.machine.update(state=state, job={"file": "A.nc", "percent": 5, "runTimeSec": 9})
            self.refused("running this program. Nothing was sent", "/upload", good)
            with self.assertRaisesRegex(ValueError, "is running"):
                self.tool("controller_upload", {"name": "timing.nc", "source": PROGRAM})
        self.fake.machine.update(state="ready", busy="sending")
        self.refused("sending another file", "/upload", good)
        self.fake.machine["busy"] = "none"
        self.refused("plain text", "/upload", {"name": "a.nc", "content": "G3-12345-6.00\x00\x01"})
        self.assertEqual(self.fake.transfers, {})

    def test_another_file_may_be_stored_during_a_job(self):
        self.fake.machine["state"] = "running"
        self.connect()
        self.ask("/upload", {"name": "next.nc", "content": "G21\nM30\n"})
        self.assertEqual(set(self.fake.stored), {"next.nc"})

    def test_a_send_that_fails(self):
        self.connect()
        self.fake.fails = "no_usb_drive"
        self.refused("No USB flash drive", "/upload", {"name": "a.nc", "content": "G21\nM30\n"})
        self.assertEqual(self.fake.stored, {})

    def test_cutters_without_a_name_are_found(self):
        self.connect()
        got = self.ask("/check", {"name": "a.nc", "content": "T1 M6\nT11 M6\nM30\n"})
        self.assertEqual((got["missing"], [t["name"] for t in got["tools"]]), ([11], ["6 mm flat end mill", None]))
        self.assertEqual(self.fake.transfers, {})


class Tools(Case):
    def test_mcp(self):
        self.connect()
        table = self.tool("controller_tools")
        first = table["tools"][0]
        self.assertEqual((first["index"], first["name"], first["diameter"], first["in_spindle"]), (1, "6 mm flat end mill", 6, True))
        self.assertEqual(self.tool("controller_status")["machine"]["state"], "ready")
        self.assertEqual(self.tool("controller_check_tools", {"source": "T11 M6\nM30\n"})["missing"], [11])
        sent = self.tool("controller_upload", {"name": "timing.nc", "source": PROGRAM})
        self.assertEqual((sent["loaded"], sent["uploaded"]["bytes"]), (False, len(PROGRAM)))
        self.assertIn("missing", sent["tool_check"])
        self.assertEqual(self.fake.stored["timing.nc"], PROGRAM.encode())

    def test_the_screen_is_a_picture_in_the_answer(self):
        self.connect()
        asked = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "controller_screen", "arguments": {}}}
        done = run("mcp", root=self.server.root, env={"MILLROOM_URL": self.server.url}, stdin=json.dumps(asked) + "\n")
        content = json.loads(done.stdout.splitlines()[0])["result"]["content"]
        self.assertEqual([c["type"] for c in content], ["text", "image"])
        self.assertTrue(content[1]["data"].startswith("iVBORw0KGgo"))
        self.assertTrue((self.server.root / json.loads(content[0]["text"])["picture"]).is_file())


class Choice(unittest.TestCase):
    def test_udp_is_the_default_and_says_what_it_cannot_do(self):
        server = Server(project())
        got = server.api("/api/controller/status")
        self.assertNotIn("backend", got)
        for path, data in (("screen", None), ("machines", None), ("check", {"name": "a.nc", "content": "M30\n"})):
            with self.assertRaisesRegex(ValueError, "needs MASSO Link 3"):
                server.api("/api/controller/" + path, data)
        with self.assertRaisesRegex(ValueError, "needs MASSO Link 3"):
            call_tool("controller_screen", root=server.root, env={"MILLROOM_URL": server.url})

    def test_a_wrong_setting_stops_the_start(self):
        for env, words in [({"MILLROOM_CONTROLLER": "Link3"}, "must be udp or link3"), ({"MILLROOM_CONTROLLER": "link3"}, "needs MILLROOM_LINK3_API"),
                           ({"MILLROOM_CONTROLLER": "link3", "MILLROOM_LINK3_API": "api.json"}, "full path")]:
            root = project()
            done = subprocess.run([SERVER, "serve", "--port", "0"], env=environment(root, **env), cwd=root, capture_output=True, text=True, timeout=20)
            self.assertNotEqual(done.returncode, 0)
            self.assertRegex(done.stderr, words)


class Add(unittest.TestCase):
    def setUp(self):
        self.fake = FakeLink3(folder()).start()
        self.addCleanup(self.fake.stop)

    def add(self, ip, code, *more):
        done = run("link3", "add", "--ip", ip, *more, root=project(), stdin=code + "\n", env={"MILLROOM_LINK3_API": self.fake.file})
        for text in (done.stdout, done.stderr):
            self.assertNotIn(self.fake.token, text)
            self.assertNotIn(code, text)
        return done

    def test_a_new_machine_and_a_new_code(self):
        self.fake.machines.clear()
        done = self.add("192.168.1.60", CODE, "--name", "Onefinity")
        self.assertEqual((done.returncode, json.loads(done.stdout)["connection"]), (0, "connected"), done.stderr)
        done = self.add("192.168.1.60", "wrong1")
        self.assertEqual((done.returncode, json.loads(done.stdout)["connection"]), (1, "pin_required"), done.stderr)
        self.assertEqual(len(self.fake.machines), 1)
        self.assertEqual([a[0] for a in self.fake.asked if a[0] in ("POST", "PATCH")], ["POST", "PATCH"])

    def test_a_code_that_cannot_be_right_is_not_sent(self):
        self.assertNotEqual(self.add("192.168.1.60", "too long code").returncode, 0)
        self.assertEqual(self.fake.asked, [])
