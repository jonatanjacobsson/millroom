"""The machine of whoever runs a copy: what they did not state is never taken from the author's machine."""
import contextlib
import io
import json
import subprocess
import unittest
import urllib.request

from scripts import try_app
from tests import core

SMALL = {"stock": [0, 0, -12, 80, 55, 0], "material": "pine", "fixtures": [[60, 0, 0, 75, 15, 90], [10, 95, 0, 40, 115, 90]],
         "tool": {"name": "6 mm", "diameter": 6, "flute": 12, "stickout": 22, "holder": 25, "rpm_limit": 12000, "center_cut": True},
         "rectangle": {"x": 10, "y": 10, "width": 40, "height": 25, "depth": 2, "stepdown": 1, "clearance": 5, "rpm": 8000,
                       "feed": 300, "plunge": 90}}


def findings(server):
    report = server.api("/api/review", SMALL)["report"]
    return " ".join(str(e) for e in report["errors"] + report.get("findings", [])), " ".join(report["limitations"])


class StartGuide(unittest.TestCase):
    def installed(self):
        root = core.project(profile={"controller": None})
        (root / "installed.json").write_text("{}")
        server = core.Server(root)
        self.addCleanup(server.stop)
        return server

    def test_a_downloaded_copy_knows_nothing_until_it_is_told(self):
        server = self.installed()
        self.assertEqual((server.api("/api/machine")["setup"], server.api("/api/machine")["installed"]), (None, True))
        found, limits = findings(server)
        self.assertNotIn("Z plate reaches", found)
        self.assertNotIn("Router body reaches", found)
        self.assertIn("not checked", limits)
        self.assertIn("router", server.api("/setup-geometry.json")["unknown"])
        self.assertIsNone(server.api("/api/profile")["controller"])

    def test_a_stated_router_is_checked_and_the_plate_is_not(self):
        server = self.installed()
        for router in ({"router": "makita"}, {"router": "other", "router_diameter_mm": 80}):
            server.api("/api/machine", router)
            found, limits = findings(server)
            self.assertIn("Router body reaches", found, router)
            self.assertNotIn("Z plate reaches", found)
            self.assertIn("Z plate, Z reach and dust boot are not checked", limits)

    def test_the_frame_is_shown_and_checked_only_for_who_has_it(self):
        server = self.installed()
        job = {**SMALL, "frame": {"middle_x": 40, "front_y": -100}, "screws": [{"x": 5, "y": 50, "length": 60}]}
        journeyman = "Onefinity Journeyman 48 × 32"
        for answers, drawn, checked in (
            (None, False, False), ({"model": journeyman}, False, False), ({"model": journeyman, "frame": "other"}, False, False),
            ({"model": "Onefinity Foreman 48 × 48", "frame": "qcw"}, True, False), ({"model": journeyman, "frame": "qcw"}, True, True),
        ):
            if answers:
                server.api("/api/machine", answers)
            self.assertEqual(server.api("/setup-geometry.json")["frame"], drawn, answers)
            report = server.api("/api/review", job)["report"]
            self.assertEqual("frame" in report, checked, answers)
            self.assertEqual("What lies under the table's surface is not checked" in " ".join(report["limitations"]), not checked, answers)

    def test_the_long_check_says_what_it_left_out_and_uses_the_stated_area(self):
        server = self.installed()
        server.api("/api/machine", {"router": "makita", "area_mm": [60, 60], "controller": "masso6"})
        self.assertEqual(server.api("/api/profile")["firmware"], "v6")
        self.assertNotIn("setup", server.api("/api/profile"))
        nc = server.api("/api/review", SMALL)["source"]
        state = server.api("/api/validate", {"nc": nc, "job": SMALL})
        for _ in range(600):
            if state["state"] in ("done", "error"):
                break
            core.time.sleep(0.05)
            state = server.api("/api/validate/" + state["id"])
        self.assertEqual(state["state"], "done", state)
        text = json.dumps(state)
        self.assertIn("plate dimensions missing", text)
        self.assertNotIn("10160", text)  # the author's fastest move

    def checked(self, server, job):
        nc = server.api("/api/review", job)["source"]
        state = server.api("/api/validate", {"nc": nc, "job": job})
        for _ in range(600):
            if state["state"] in ("done", "error"):
                break
            core.time.sleep(0.05)
            state = server.api("/api/validate/" + state["id"])
        self.assertEqual(state["state"], "done", state)
        return json.dumps(state, ensure_ascii=False)

    def test_a_stated_plate_height_is_checked_by_height_alone(self):
        server = self.installed()
        server.api("/api/machine", {"plate_height_mm": 80})  # the clamps of SMALL go up to 90 mm, 102 above the table
        found, limits = findings(server)
        self.assertIn("Z plate may reach fixture 1 · it stays 80 mm above the table, and this goes up to 102 mm", found)
        self.assertNotIn("Router body reaches", found)
        self.assertIn("The Z plate is checked by its height alone, 80 mm above the table", limits)
        self.assertIn("Router, Z reach and dust boot are not checked", limits)
        server.api("/api/machine", {"plate_height_mm": 120})
        self.assertNotIn("Z plate may reach", findings(server)[0])

    def test_a_stated_z_travel_is_compared_with_the_program(self):
        server = self.installed()
        server.api("/api/machine", {"z_travel_mm": 133})
        self.assertIn("compares the Z travel, 133 mm", findings(server)[1])
        self.assertNotIn("z_span", self.checked(server, SMALL))
        high = {**SMALL, "fixtures": [], "rectangle": {**SMALL["rectangle"], "clearance": 60}}
        server.api("/api/machine", {"z_travel_mm": 40})
        self.assertIn("z_span", self.checked(server, high))
        server.api("/api/machine", {"router": "unknown"})  # left out: not checked, and it says so
        text = self.checked(server, high)
        self.assertNotIn("z_span", text)
        self.assertIn("Z travel at the stated stickout", text)
        self.assertIn("Z reach", findings(server)[1])

    def test_wrong_answers_are_refused_and_nothing_is_stored(self):
        server = self.installed()
        for bad in ({"router": "other"}, {"area_mm": [1, 2]}, {"controller": "x"}, {"frame": "x"}, {"plate_height_mm": -1}, {"z_travel_mm": "133"}):
            with self.assertRaises(ValueError):
                server.api("/api/machine", bad)
        self.assertFalse((server.root / "my-machine.json").exists())

    def test_no_controller_is_looked_for_before_the_user_named_one(self):
        server = self.installed()
        link = server.api("/api/controller")
        self.assertEqual((link["host"], link["auto"]), ("", False))
        with self.assertRaisesRegex(ValueError, "Type the address"):
            server.api("/api/controller/connect", {})

    def test_a_server_tells_how_to_connect_but_changes_no_settings(self):
        server = self.installed()
        said = server.api("/api/connect")
        self.assertEqual((said["own_computer"], said["clients"], said["command"]["args"]), (False, [], ["mcp"]))
        with self.assertRaisesRegex(ValueError, "Only the app"):
            server.api("/api/connect", {"client": "claude-desktop"})

    def test_the_workshop_keeps_its_own_sizes_until_someone_answers(self):
        server = core.Server(core.project())
        self.addCleanup(server.stop)
        self.assertFalse(server.api("/api/machine")["installed"])
        self.assertNotIn("unknown", server.api("/setup-geometry.json"))
        self.assertNotIn("frame", server.api("/setup-geometry.json"))
        self.assertIn("Z plate reaches", findings(server)[0])
        server.api("/api/machine", {"router": "makita"})
        self.assertNotIn("Z plate reaches", findings(server)[0])
        server.api("/api/machine", {"forget": True})
        self.assertIn("Z plate reaches", findings(server)[0])


class Start(unittest.TestCase):
    """`millroom start`: the app of someone who double-clicks the program."""

    def start(self, root, *more):
        process = subprocess.Popen([core.SERVER, "--root", str(root), "start", *more], env=core.environment(root), text=True,
                                   stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.addCleanup(process.stdout.close)
        self.addCleanup(process.wait)
        self.addCleanup(process.kill)
        return process, process.stdout.readline().split()[-1]

    def test_a_second_start_finds_the_first(self):
        root = core.project()
        first, url = self.start(root, "--no-window")
        self.assertTrue(url.startswith("http://127.0.0.1:87"), url)
        with urllib.request.urlopen(url + "api/machine") as answer:
            self.assertEqual(json.load(answer)["root"], str(root))
        second, again = self.start(root, "--no-window")
        self.assertEqual(again, url)
        self.assertEqual(second.wait(10), 0)
        self.assertIsNone(first.poll())
        other, elsewhere = self.start(core.project(), "--no-window")  # another folder gets a port of its own
        self.assertNotEqual(elsewhere, url)
        self.assertIsNone(other.poll())

    def test_an_agent_makes_a_part_in_the_app(self):
        root = core.project(profile={"controller": None})
        (root / "installed.json").write_text("{}")
        _, url = self.start(root, "--no-window")
        with contextlib.redirect_stdout(io.StringIO()):
            try_app.make_a_part(url.rstrip("/"), [core.SERVER, "--root", str(root), "mcp"], core.environment(root, MILLROOM_URL=None))

    def test_without_a_window_nothing_is_brought_to_the_front(self):
        self.assertEqual(core.server().api("/api/front", {}), {"shown": False})


if __name__ == "__main__":
    unittest.main()
