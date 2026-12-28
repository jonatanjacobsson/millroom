"""Handoff to a made-up controller. Started by test_render_loop.py in a network without any other machine."""
import socket
import subprocess
import unittest

from tests.core import Server, program_from
from tests.fake_controller import FakeController
from tests.render_cases import fixture

PROFILE = dict(controller="G3-Touch-12345", firmware="5-Axis v5.09", installed_tool="Fixture cutter", setup_source="Unit test only",
               g54_tool_center_bounds_mm={"X": [-5, 80], "Y": [-5, 80], "Z": [-5, 10]}, clearance_z_mm=4, lowest_tip_z_mm=-4,
               max_feed_mm_min=800, max_plunge_mm_min=200, rpm_range=[1000, 12000])


class Handoff(unittest.TestCase):
    def setUp(self):
        self.fake = FakeController(65535)
        self.fake.start()
        self.addCleanup(self.fake.close)
        self.server = Server(profile=PROFILE)
        self.addCleanup(self.server.stop)
        self.job = fixture("groove")[0]
        self.job.update(brief="Unit test", material="Test stock", synthetic=False)
        self.job["tool"]["name"] = "Fixture cutter"

    def prepare(self):
        report = self.server.api("/api/review", self.job)["report"]
        return self.server.api("/api/handoff", dict(job=self.job, revision=report["revision"], sha256=report["sha256"]))

    def send(self, packet):
        return self.server.api("/api/handoff/send", packet)

    def test_synthetic_and_blocked_stay_offline(self):
        self.job["synthetic"] = True
        with self.assertRaisesRegex(ValueError, "Synthetic"):
            self.prepare()
        self.job["synthetic"] = False
        self.server.profile({**PROFILE, "installed_tool": None})
        with self.assertRaisesRegex(ValueError, "Blocked"):
            self.prepare()
        self.assertEqual(self.fake.uploads, [])

    def test_confirm_exact_bytes_and_invalidate_changes(self):
        self.server.api("/api/controller/connect", {"host": "127.0.0.1"})
        packet = self.prepare()
        with self.assertRaisesRegex(ValueError, "Confirm"):
            self.send(packet)
        packet["confirm"] = True
        self.assertEqual(self.fake.uploads, [])
        self.send(packet)
        self.assertEqual(b"".join(self.fake.chunks).decode(), program_from(self.job))
        path = self.server.root / packet["folder"] / packet["name"]
        path.write_text("changed")
        with self.assertRaisesRegex(ValueError, "Stored NC changed"):
            self.send(packet)
        self.server.profile({**PROFILE, "clearance_z_mm": 6})
        with self.assertRaisesRegex(ValueError, "changed"):
            self.send(packet)
        self.assertEqual(len(self.fake.uploads), 1)

    def test_a_new_series_follows_the_counter_of_the_controller(self):
        self.assertEqual(self.server.api("/api/series")["next"], 1)
        self.server.api("/api/controller/connect", {"host": "127.0.0.1"})
        self.assertEqual(self.server.api("/api/series")["next"], 75)  # the made-up controller has run 74 jobs


if __name__ == "__main__":
    subprocess.run(["ip", "link", "set", "lo", "up"], check=True)
    names = [name for _, name in socket.if_nameindex()]
    assert names == ["lo"], f"not alone in the network namespace: {names}"
    unittest.main()
