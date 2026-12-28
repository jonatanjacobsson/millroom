import unittest

from tests.core import Server, analyze, read


class Workshop(unittest.TestCase):
    def setUp(self):
        self.j = read("examples/setup.json")

    def findings(self):
        return "\n".join(analyze(self.j, {})["report"]["errors"])

    def test_swept_fixture(self):
        self.assertNotIn("fixture", self.findings())
        self.j["fixtures"] = [[25, 5, 0, 30, 18, 12]]
        for n in (8, 13):  # M8 comes before M3
            self.assertIn(f"L{n} Cutter", self.findings())

    def test_holder_only(self):
        self.j["fixtures"] = [[25, 17, 0, 30, 19, 30]]
        self.assertIn("Holder intersects", self.findings())
        self.assertNotIn("Cutter or shank", self.findings())

    def test_tool_limits(self):
        self.j["tool"].update(center_cut=False, flute=1, rpm_limit=5000)
        for msg in ["non-center", "RPM limit", "Unfluted"]:
            self.assertIn(msg, self.findings())

    def test_rapid(self):
        self.j.pop("rectangle")
        self.j["source"] = "G21 G17 G54 G90\nG0 Z6\nX10 Y10\nG0 Z-1\nM30"
        self.assertIn("L4 Rapid intersects stock", self.findings())

    def test_z0_on_the_table(self):
        """The same program with Z counted from the table under the stock gives the same findings."""
        self.j.pop("rectangle")
        low, thick = self.j["stock"][2], -self.j["stock"][2]
        body = "G21 G17 G54 G90\nG0 Z{}\nX10 Y10\nG0 Z{}\nG1 X20 F300\nG1 Z{}\nG0 Z{}\nM30"
        self.j["source"] = body.format(6, -1, low, 6)
        top = analyze(self.j, {})["report"]["errors"]
        self.j["stock"] = self.j["stock"][:2] + [0] + self.j["stock"][3:5] + [thick]
        self.j["source"] = body.format(6 + thick, thick - 1, 0, 6 + thick)
        report = analyze(self.j, {})["report"]
        self.assertTrue(any("Rapid intersects stock" in e for e in top))
        self.assertTrue(any("Tip at or below stock bottom" in e for e in top))
        self.assertEqual(report["errors"], top)
        self.assertTrue(any("Z0 is the table" in t for t in report["limitations"]))
        self.j["stock"][2] = 1
        with self.assertRaisesRegex(ValueError, "table under it"):
            analyze(self.j, {})

    def test_long_programs(self):
        self.j.pop("rectangle")
        head, tail = "G21 G17 G54 G90\nG0 Z6\n", "M30\n"
        self.j["source"] = head + "G0 X10 Y10\nG0 X11 Y10\n" * 50000 + tail
        self.assertEqual(len(analyze(self.j, {})["report"]["moves"]), 100001)
        self.j["source"] = head + "G0 X10\n" * 1_000_000 + tail
        with self.assertRaisesRegex(ValueError, "Maximum 1,000,000 lines"):
            analyze(self.j, {})

    def test_generated_programs_keep_z0_on_top(self):
        self.j["stock"] = self.j["stock"][:2] + [0] + self.j["stock"][3:5] + [18]
        with self.assertRaisesRegex(ValueError, "generated programs"):
            analyze(self.j, {})

    def test_tapered_ball(self):
        self.j["tool"].update(shape="tapered_ball", diameter=5.5, tip_radius=0.8, angle_deg=4.5)
        self.assertEqual(analyze(self.j, {})["job"]["tool"]["tip"], "tapered_ball")
        self.j["tool"]["diameter"] = 1.6  # the tip, as catalogs state it: the widest follows from angle and flute
        tool = analyze(self.j, {})["job"]["tool"]
        self.assertGreater(tool["diameter"], 1.6)
        self.assertIn("widest cutting diameter", tool["notes"][0])
        self.j["tool"]["diameter"] = 1.2
        with self.assertRaisesRegex(ValueError, "widest"):
            analyze(self.j, {})

    def test_missing_setup(self):
        self.assertEqual(analyze(self.j, {})["report"]["status"], "BLOCKED")

    def test_revision(self):
        server = Server()
        self.addCleanup(server.stop)
        server.api("/api/tools", self.j["tool"])
        first = server.api("/api/jobs", self.j)["data"]
        self.j["material"] = "changed"
        second = server.api("/api/jobs", self.j)["data"]
        self.assertNotEqual(first["report"]["revision"], second["report"]["revision"])
        self.assertEqual(server.api("/api/jobs")[1]["data"], first)
        self.assertEqual(len(server.api("/api/tools")), 1)
        with self.assertRaises(ValueError):
            server.api("/api/start", self.j)

    def test_the_cutters_in_the_workshop(self):
        for t in read("inventory/cmt.json"):
            with self.subTest(t["sku"]):
                t = {"name": t["sku"], **{k: v for k, v in t.items() if v is not None}}
                for key in ("stickout", "holder", "rpm_limit", "center_cut"):
                    t.pop(key, None)
                self.j["tool"] = t
                with self.assertRaisesRegex(ValueError, "Incomplete tool"):
                    self.findings()
                t.update(stickout=40, holder=40, rpm_limit=9000, center_cut=False)
                # every shape is reviewed; only the pointed engraving cutter may go straight down
                self.assertEqual("non-center" in self.findings(), t["shape"] != "engraving", t["shape"])


if __name__ == "__main__":
    unittest.main()
