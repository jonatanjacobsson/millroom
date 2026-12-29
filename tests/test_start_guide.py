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

    def test_wrong_answers_are_refused_and_nothing_is_stored(self):
        server = self.installed()
        for bad in ({"router": "other"}, {"area_mm": [1, 2]}, {"controller": "x"}):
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
