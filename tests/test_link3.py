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
        self.assertEqual(set(got) - set(udp), {"backend", "link", "machine", "transfer", "events", "screen"})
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

    def test_a_slow_answer_does_not_undo_a_newer_event(self):
        self.connect()
        self.assertTrue(until(lambda: self.fake.streams))
        time.sleep(1.2)  # so that the next page asks the machine again
        on_its_way, arrive = threading.Event(), threading.Event()
        self.fake.slow.append((on_its_way, arrive))
        page = threading.Thread(target=self.ask)
        page.start()
        self.assertTrue(on_its_way.wait(4))
        self.fake.change(state="waiting", waiting={"reason": "tool_change"})
        time.sleep(0.3)  # the event is there before the answer
        arrive.set()
        page.join()
        for _ in range(5):
            time.sleep(0.3)
            got = self.ask()
        self.assertEqual([e["text"] for e in got["events"]], ["Waits for a tool change"])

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
        self.rule("GET", f"/machines/{ID}/tools", 503, "masso_busy", times=2)
        self.assertEqual(len(self.ask("/tools")["tools"]), 2)
        self.rule("GET", f"/machines/{ID}/tools", 503, "masso_busy", times=9)
        self.refused("busy. Try again", "/tools")

    def test_old_software_and_refusals(self):
        self.connect()
        for status, error, words in [(501, "firmware_too_old", "It needs V6"), (422, "not_supported", "It needs V6"),
                                     (409, "pin_required", "needs its access code"), (409, "not_connected", "off or not on")]:
            self.rule("GET", f"/machines/{ID}/tools", status, error)
            self.refused(words, "/tools")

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
        got = self.ask("/check", {"name": "a.nc", "content": "T105 M6\nM30\n"})
        self.assertEqual((got["missing"], got["tools"][0]["name"]), ([], "Knife 1"))  # MASSO Link calls a head missing
        got = self.ask("/check", {"name": "a.nc", "content": "T1 M6\nT11 M6\nM30\n"})
        self.assertEqual((got["missing"], [t["name"] for t in got["tools"]]), ([11], ["6 mm flat end mill", None]))
        self.assertEqual(self.fake.transfers, {})


class Screen(Case):
    PLACE = {"x": 41.683, "y": 70.836, "z": -6.007, "a": 9.728}

    def pictures(self):
        return len([a for a in self.fake.asked if a[1].split("?")[0].endswith("/screen")])

    def seen(self):
        return until(lambda: (lambda n: n if n["id"] else None)(self.ask("/live")))

    def test_the_place_is_read_and_all_viewers_share_a_picture(self):
        self.connect()
        self.assertIsNone(self.ask("/status")["screen"]["id"])
        self.refused("no picture yet", "/picture")
        self.assertEqual(self.pictures(), 0)  # status and the last picture never ask the machine
        got = self.seen()
        read = got["reading"]
        self.assertEqual((read["work"], read["machine"], read["offset"], read["line"], read["feed"]), (self.PLACE, self.PLACE, "G54", 122, 1000))
        self.assertLess(got["age_s"], 5)
        self.assertGreater(got["at"], time.time() - 10)
        for path in ("/live", "/live", "/screen", "/picture", "/live"):
            self.assertEqual(self.ask(path)["id"], got["id"])
        self.assertEqual(self.pictures(), 1)
        self.assertTrue(until(lambda: self.ask("/live")["id"] == got["id"] + 1))  # some seconds later
        self.assertEqual(self.pictures(), 2)

    def test_the_switch_stops_every_picture_and_lasts(self):
        self.connect()
        self.seen()
        self.assertFalse(self.ask("/live", {"on": False})["on"])
        before = self.pictures()
        time.sleep(3.5)
        self.assertFalse(self.ask("/live")["on"])
        self.refused("turned off in Millroom", "/screen")
        self.refused("must be true or false", "/live", {"on": 1})
        self.server.stop()
        self.server = Server(self.server.root, env=self.env)
        self.connect()
        self.assertFalse(self.ask("/live")["on"])
        time.sleep(0.3)
        self.assertEqual(self.pictures(), before)
        self.assertTrue(self.ask("/live", {"on": True})["on"])
        self.assertTrue(self.seen())

    def test_after_a_failure_the_machine_is_left_alone(self):
        self.connect()
        self.rule("GET", f"/machines/{ID}/screen", 422, "not_supported", times=9)
        got = until(lambda: (lambda n: n if n["error"] else None)(self.ask("/live")))
        self.assertIn("It needs V6", got["error"])
        self.assertIsNone(got["reading"])
        before = self.pictures()
        time.sleep(3.5)
        self.ask("/live")
        self.refused("It needs V6", "/screen")
        self.assertEqual(self.pictures(), before)

    def test_signal_and_hours(self):
        self.connect()
        got = self.ask("/health")
        self.assertEqual((got["wifi"]["dbm"], got["wifi"]["quality"], got["spindle_hours"], got["lubrication"]["due"], got["problem"]), (-77, "weak", 12.5, False, None))
        asked = len(self.fake.asked)
        self.ask("/health")
        self.assertEqual([a[1] for a in self.fake.asked[asked:] if "wifi" in a[1]], [])


class Tools(Case):
    def test_mcp(self):
        self.connect()
        table = self.tool("controller_tools")
        first = table["tools"][0]
        self.assertEqual((first["index"], first["name"], first["diameter"], first["in_spindle"]), (1, "6 mm flat end mill", 6, True))
        self.assertEqual(self.tool("controller_status")["machine"]["state"], "ready")
        self.assertEqual(self.tool("controller_check_tools", {"source": "T11 M6\nM30\n"})["missing"], [11])
        place = self.tool("controller_position")
        self.assertEqual((place["reading"]["work"], place["reading"]["line"], place["file"]), (Screen.PLACE, 122, "Plate 4 holes.nc"))
        self.assertIn("age_s", place)
        self.assertEqual(self.tool("controller_health")["spindle_hours"], 12.5)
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


class Table(Case):
    """Changes of the tool table: a list first, then the write of exactly that list."""

    WANTED = [{"index": 1, "name": "Planfras", "diameter": 34.9}, {"index": 6, "name": "6mm downcut", "type": "End mill", "diameter": 6}]

    def plan(self, tools=None):
        return self.ask("/tools/plan", {"tools": tools or self.WANTED})

    def changed(self):
        """What was asked of MASSO Link beside questions."""
        return [(m, p) for m, p, _ in self.fake.asked if m != "GET"]

    def test_the_list_changes_nothing(self):
        self.connect()
        got = self.plan()
        self.assertCountEqual([(c["index"], c["field"], c["from"], c["to"]) for c in got["changes"]],
                              [(1, "name", "6 mm flat end mill", "Planfras"), (1, "diameter", 6, 34.9), (6, "name", None, "6mm downcut"), (6, "type", None, "End mill"),
                               (6, "diameter", None, 6)])
        self.assertFalse(any(c["measured"] for c in got["changes"]) or got["written"])
        self.assertTrue(any("T1 is the cutter in the spindle" in w for w in got["warnings"]))
        self.assertEqual((self.changed(), self.fake.staged), ([], {}))

    def test_write_and_read_back(self):
        self.connect()
        plan = self.plan()["plan"]
        got = self.ask("/tools/write", {"plan": plan})
        self.assertEqual((got["written"], got["verified"], got["problem"]), (True, True, None))
        rows = {t["tool"]: t for t in self.fake.tools}
        self.assertEqual((rows[1]["name"], rows[1]["zOffset"], rows[1]["notes"], rows[6]["name"]), ("Planfras", -31.25, "Carbide, 2 flutes", "6mm downcut"))
        self.assertNotEqual(rows[1]["diameter"], 34.9)  # a 32-bit number, as from the real machine
        self.assertEqual(self.changed(), [("PATCH", f"/machines/{ID}/tools/1"), ("PATCH", f"/machines/{ID}/tools/6"), ("POST", "/tools/send"), ("POST", f"/machines/{ID}/tools/read")])
        self.refused("not known, or was used already", "/tools/write", {"plan": plan})
        again = self.plan()
        self.assertEqual((again["plan"], again["changes"], again["unchanged"]), (None, [], [1, 6]))
        self.assertEqual(self.ask("/tools")["tools"][0]["diameter"], 34.9)

    def test_measured_fields_are_marked_and_clear_empties_only_the_named_tool(self):
        self.connect()
        got = self.plan([{"index": 1, "z_offset": -30.5, "reset_life": True}])
        self.assertEqual([(c["field"], c["measured"]) for c in got["changes"]], [("z_offset", True), ("reset_life", False)])
        self.assertTrue(any("Z offset, mm is measured at the machine" in w for w in got["warnings"]))
        self.assertTrue(self.ask("/tools/write", {"plan": got["plan"]})["verified"])
        self.assertEqual((self.fake.tools[-1]["zOffset"], self.fake.tools[-1]["lifeUsed"], self.fake.tools[-1]["name"]), (-30.5, 0, "6 mm flat end mill"))
        got = self.plan([{"index": 1, "clear": True}])
        self.assertTrue(all(c["to"] is None for c in got["changes"]) and any("is emptied" in w for w in got["warnings"]))
        self.assertTrue(self.ask("/tools/write", {"plan": got["plan"]})["verified"])
        self.assertEqual([t["tool"] for t in self.fake.tools], [105])

    def test_a_table_that_changed_needs_a_new_list(self):
        self.connect()
        plan = self.plan()["plan"]
        self.fake.tools[0]["name"] = "typed at the machine"
        self.fake.revision += 1
        self.refused("has changed since the list was made", "/tools/write", {"plan": plan})
        self.assertEqual(self.changed(), [])

    def test_what_stops_a_change(self):
        self.connect()
        plan = self.plan()["plan"]
        for fields, words in [({"state": "running"}, "runs or waits"), ({"state": "waiting"}, "runs or waits"), ({"state": "unknown"}, "not known"),
                              ({"serial": 7}, "not G3-12345"), ({"busy": "sending"}, "is sending"), ({"connection": "offline"}, "off or not on the network")]:
            before = dict(self.fake.machine)
            self.fake.change(**fields)
            self.refused(words, "/tools/plan", {"tools": self.WANTED})
            self.refused(words, "/tools/write", {"plan": plan})
            self.fake.change(**before)
        self.fake.staged[3] = {"tool": 3, "name": "typed in MASSO Link", "changed": True}
        self.refused("already holds changes of 1 tools", "/tools/plan", {"tools": self.WANTED})
        self.refused("already holds changes of 1 tools", "/tools/write", {"plan": plan})
        self.assertIn(3, self.fake.staged)
        self.fake.staged.clear()
        for n in (105, 118):
            self.refused("only set at the machine", "/tools/plan", {"tools": [{"index": n, "name": "a"}]})
        self.refused("in the list twice", "/tools/plan", {"tools": [{"index": 1, "name": "a"}, {"index": 1, "name": "b"}]})
        self.refused("must be the digest", "/tools/write", {})
        self.assertEqual(self.changed(), [])

    def test_the_machine_says_no(self):
        self.connect()
        for code, words in [(14, "tool window is open.*Nothing was changed"), (15, "locked.*Nothing was changed"), (16, "changed in the meantime.*Nothing was changed"),
                            (10, "did not answer.*not known whether")]:
            self.fake.send_code = code
            self.refused(words, "/tools/write", {"plan": self.plan()["plan"]})
            self.assertEqual((self.fake.staged, self.fake.tools[0]["name"]), ({}, "6 mm flat end mill"))

    def test_nothing_is_sent_when_the_changes_are_not_as_meant(self):
        self.connect()
        plan = self.plan()["plan"]
        self.rule("PATCH", f"/machines/{ID}/tools/6", 422, "invalid_tool")
        self.refused("Nothing was sent to the machine", "/tools/write", {"plan": plan})
        self.assertEqual((self.fake.staged, self.fake.sends), ({}, []))

    def test_changes_that_could_not_be_taken_back_are_taken_back_before_the_next_list(self):
        self.connect()
        plan = self.plan()["plan"]
        self.rule("PATCH", f"/machines/{ID}/tools/6", 422, "invalid_tool")
        self.rule("DELETE", f"/machines/{ID}/tools/changes", 500, "broken")
        self.refused("still wait in MASSO Link", "/tools/write", {"plan": plan})
        self.assertEqual(list(self.fake.staged), [1])
        self.assertTrue(self.plan()["plan"])
        self.assertEqual(self.fake.staged, {})

    def test_a_table_read_back_wrong_is_told(self):
        self.connect()
        self.fake.mangle = lambda row: {**row, "diameter": 1}
        got = self.ask("/tools/write", {"plan": self.plan([{"index": 1, "name": "Planfras"}])["plan"]})
        self.assertEqual((got["written"], got["verified"]), (True, False))
        self.assertIn("not as wanted for T1", got["problem"])

    def test_mcp(self):
        self.connect()
        got = self.tool("controller_tools_plan", {"tools": self.WANTED})
        self.assertIn("after the person said yes", got["note"])
        self.assertTrue(self.tool("controller_tools_write", {"plan": got["plan"]})["verified"])


class Alerts(Case):
    def wait(self, **data):
        return self.ask("/alerts", data)

    def later(self, seconds, **fields):
        timer = threading.Timer(seconds, self.fake.change, kwargs=fields)
        timer.start()
        self.addCleanup(timer.cancel)

    def job(self, percent, seconds):
        return {"file": "Plate 4 holes.nc", "percent": percent, "runTimeSec": seconds}

    def test_nothing_yet_and_then_a_tool_change(self):
        self.fake.machine.update(state="running")
        self.connect()
        self.assertTrue(until(lambda: self.fake.streams))
        first = self.wait(seconds=0.5)
        self.assertEqual((first["alerts"], first["nothing_yet"], first["now"]["state"]), ([], True, "running"))
        self.later(0.7, state="waiting", waiting={"reason": "tool_change"}, toolInSpindle=6)
        begun = time.monotonic()
        got = self.wait(cursor=first["cursor"], seconds=20)
        self.assertLess(time.monotonic() - begun, 4)
        a = got["alerts"][0]
        self.assertEqual((a["kind"], a["file"], a["percent"], a["run_time_s"], a["active_tool"]), ("tool_change", "Plate 4 holes.nc", 42, 372, 6))
        # without a cursor it answers at once while the machine still waits, and with the new one it does not
        self.assertEqual(self.wait(seconds=20)["alerts"][0]["cursor"], a["cursor"])
        self.assertTrue(self.wait(cursor=got["cursor"], seconds=0)["nothing_yet"])

    def test_what_happens_between_two_calls_is_not_missed(self):
        self.fake.machine.update(state="running")
        self.connect()
        self.assertTrue(until(lambda: self.fake.streams))
        cursor = self.wait(seconds=0)["cursor"]
        self.fake.change(state="waiting", waiting={"reason": "tool_change"})
        self.fake.change(state="running", waiting=None, job=self.job(60, 500))
        self.fake.change(state="ready", job=self.job(100, 900))
        until(lambda: self.ask()["machine"]["state"] == "ready")
        self.assertEqual([a["kind"] for a in self.wait(cursor=cursor, seconds=5)["alerts"]], ["tool_change", "finished"])
        self.assertTrue(self.wait(seconds=0)["nothing_yet"])

    def test_an_estop_is_one_alert(self):
        self.fake.machine.update(state="running")
        self.connect()
        self.assertTrue(until(lambda: self.fake.streams))
        cursor = self.wait(seconds=0)["cursor"]
        for code, text in ((129, "Emergency stop"), (1, "X motor alarm"), (2, "Y motor alarm")):
            self.fake.change(state="alarm", alarm={"code": code, "text": text})
        until(lambda: self.ask()["machine"]["alarm"]["code"] == 2)
        got = self.wait(cursor=cursor, seconds=5)["alerts"]
        self.assertEqual([(a["kind"], [x["code"] for x in a["alarms"]]) for a in got], [("estop", [129, 1, 2])])

    def test_stopped_and_lost_contact(self):
        self.fake.machine.update(state="running")
        self.connect()
        self.assertTrue(until(lambda: self.fake.streams))
        cursor = self.wait(seconds=0)["cursor"]
        self.fake.change(job=self.job(50, 400))
        self.fake.change(state="ready")
        got = self.wait(cursor=cursor, seconds=10)
        self.assertEqual([(a["kind"], a["percent"]) for a in got["alerts"]], [("stopped", 50)])
        self.fake.change(event="machine.offline", connection="offline")
        got = self.wait(cursor=got["cursor"], seconds=10)
        self.assertEqual(([a["kind"] for a in got["alerts"]], got["now"]["state"]), (["lost_contact"], "no contact"))

    def test_it_takes_no_picture_and_changes_nothing(self):
        self.connect()
        self.wait(seconds=1)
        self.assertEqual({(m, p.rpartition("/")[2]) for m, p, _ in self.fake.asked}, {("GET", "version"), ("GET", "machines"), ("GET", "status"), ("GET", "events")})
        self.refused("must be 0 to 50", "/alerts", {"seconds": 600})
        self.refused("cursor must be", "/alerts", {"cursor": "a"})

    def test_no_machine_and_disconnected_by_hand(self):
        self.fake.machine.update(connection="offline")
        self.connect()
        self.fake.change(connection="connected")
        until(lambda: self.ask()["connected"])
        self.ask("/disconnect", {})
        self.refused("disconnected from the machine by hand", "/alerts", {"seconds": 1})

    def test_mcp(self):
        self.connect()
        got = self.tool("controller_wait_alert", {"seconds": 0.2})
        self.assertTrue(got["nothing_yet"] and got["cursor"] > 0)
        self.assertIn("Information only", got["note"])


class Choice(unittest.TestCase):
    def test_udp_is_the_default_and_says_what_it_cannot_do(self):
        server = Server(project())
        got = server.api("/api/controller/status")
        self.assertNotIn("backend", got)
        for path, data in (("screen", None), ("machines", None), ("live", None), ("picture", None), ("health", None), ("tools/plan", {"tools": []}), ("alerts", {}), ("check", {"name": "a.nc", "content": "M30\n"})):
            with self.assertRaisesRegex(ValueError, "needs MASSO Link 3"):
                server.api("/api/controller/" + path, data)
        with self.assertRaisesRegex(ValueError, "needs MASSO Link 3"):
            call_tool("controller_screen", root=server.root, env={"MILLROOM_URL": server.url})

    def test_a_wrong_setting_stops_the_start(self):
        for env, words in [({"MILLROOM_CONTROLLER": "Link3"}, "must be udp or link3"), ({"MILLROOM_CONTROLLER": "link3", "MILLROOM_LINK3_API": "api.json"}, "full path")]:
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
