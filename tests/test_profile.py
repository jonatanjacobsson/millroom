import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class ProfileEvidence(unittest.TestCase):
    def test_firmware_comes_from_controller_link(self):
        profile = json.loads((ROOT / "machine.json").read_text())
        link = (ROOT / "research/masso/controller-link.md").read_text()
        self.assertIn("5-Axis v6.00.04B", link)
        self.assertEqual(profile["firmware"], "5-Axis v6.00.04B")
        self.assertEqual(profile["controller"], "G3-Touch-12345")
        for key in (
            "lua_enabled",
            "setup_source",
            "g54_tool_center_bounds_mm",
            "clearance_z_mm",
            "lowest_tip_z_mm",
            "max_feed_mm_min",
            "max_plunge_mm_min",
            "rpm_range",
            "installed_tool",
        ):
            self.assertIsNone(profile[key], key)
