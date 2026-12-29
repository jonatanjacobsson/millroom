import json
import unittest

from tests.core import NEEDS_LUA, ROOT, call_tool, folder, program_from, project, read, review, run


class Checks(unittest.TestCase):
    def setUp(self):
        self.job = {k: v for k, v in read("examples/setup.json").items() if k != "rectangle"} | {"vacuum": False}
        self.j = read("examples/rectangle.json")
        self.s = program_from(self.job | {"rectangle": self.j})
        self.c = {
            "setup_source": "synthetic",
            "installed_tool": "test",
            "firmware": "test",
            "g54_tool_center_bounds_mm": {a: [-5, 40] for a in "XYZ"},
            "clearance_z_mm": 5,
            "lowest_tip_z_mm": -2,
            "max_feed_mm_min": 400,
            "max_plunge_mm_min": 100,
            "rpm_range": [1000, 9000],
        }

    def test_baseline(self):
        r = review(self.s, self.c)
        self.assertEqual(r["status"], "MANUAL REVIEW")
        self.assertEqual(
            [m["end"]["Z"] for m in r["moves"] if m["feed"] == 90], [-0.5, -1, -1.2]
        )
        self.assertEqual(review(self.s, {})["status"], "BLOCKED")
        made = folder()
        (made / "a.nc").write_text(self.s)
        run("mill", "review", made / "a.nc", "--out", made / "review")
        self.assertIn("<line", (made / "review/preview.svg").read_text())

    def test_faults(self):
        for old, new in [
            ("G21", "G20"),
            ("G90", "G91"),
            ("G17", "G41"),
            ("G54", "G55"),
            ("M3\n", "M5\n"),
            ("M5", ""),
            ("M30", ""),
            ("M30", "M30\nG0 X1"),
            ("Z5", "Z4"),
            ("X30", "X50"),
            ("F90", "F110"),
            ("F300", "F500"),
            ("S8000", "S10000"),
            ("Z-1.2", "Z-3"),
            ("G1", "G2"),
            ("G1", "G81"),
            ("G1", "G1 X1 X2"),
            ("G1", "G1 #1"),
        ]:
            with self.subTest(new=new):
                self.assertTrue(review(self.s.replace(old, new), self.c)["errors"])

    def test_modal(self):
        self.assertEqual(
            review(self.s.replace("G1 X", "X"), self.c)["moves"],
            review(self.s, self.c)["moves"],
        )

    def test_draft(self):
        for k in ("width", "stepdown", "rpm", "plunge", "depth"):
            with self.assertRaises(ValueError):
                program_from(self.job | {"rectangle": self.j | {k: 0}})

    @NEEDS_LUA
    def test_lua(self):
        events = json.loads(run("lua-check", "--events").stdout)
        self.assertEqual(len(set(events.values())), 29)
        self.assertTrue(events["12"].startswith("044-"))
        for s, ok in [
            ("local x = )", False),
            ("G21 G90", False),
            ("local x = M.fake.missing()", True),
            ('local x = "G999 X100000"', True),
            ('error("never execute")', True),
        ]:
            self.assertEqual(call_tool("lua_check", {"source": s})["syntax"], ok)

    def test_lua_is_compared_with_the_api_of_the_software(self):
        source = "local n = M.sys.get_job_counter()\nM.job.cycle_start()\n"
        old = call_tool("lua_check", {"source": source, "api": "1.0"})
        new = call_tool("lua_check", {"source": source, "api": "2.0"})
        self.assertEqual([(f["line"], f["kind"]) for f in old["findings"]], [(2, "not_in_api"), (2, "moves")])
        self.assertEqual([(f["line"], f["kind"]) for f in new["findings"]], [(1, "renamed"), (2, "moves")])
        self.assertIn("M.job.get_counter", new["findings"][0]["text"])
        now = call_tool("lua_check", {"source": source})
        self.assertEqual((now["api"], now["controller_api"]), ("2.0", "2.0"))
        before = project({**read("machine.json"), "firmware": "5-Axis v5.09"})
        installed = call_tool("lua_check", {"source": source}, root=before)  # 5.09 runs no scripts at all
        self.assertEqual((installed["api"], installed["controller_api"]), ("1.0", None))
        self.assertIn("runs no scripts", installed["controller_note"])
        with self.assertRaises(ValueError):
            call_tool("lua_check", {"source": source, "api": "3"})
        self.assertIn("M.job.get_counter", call_tool("draft_lua_app", {"button": 16, "api": "2.0"})["source"])
        with self.assertRaisesRegex(ValueError, "Lua draft refused"):
            call_tool("draft_lua_app", {"kind": "custom", "source": "M.job.cycle_start()", "api": "2.0"})

    def test_bad_profile(self):
        for bad in [
            {"max_feed_mm_min": "nan"},
            {"rpm_range": [300, 10]},
            {"g54_tool_center_bounds_mm": {}},
            {"firmware": " "},
        ]:
            self.assertEqual(review(self.s, self.c | bad)["status"], "BLOCKED")

    def test_vendor_coverage(self):
        index = json.loads((ROOT / "docs/gcodes.json").read_text())
        codes = index["local_subset"] + index["documented_but_blocked"]
        self.assertEqual(len(set(codes)), 47)
        blocked = set(index["documented_but_blocked"])
        pose_unknown = {"G28", "G53", "G38.2", "G38.6", "G92"}
        for code in codes:
            with self.subTest(code=code):
                report = review(code + "\n" + self.s, self.c)
                if code in blocked or code in pose_unknown:
                    self.assertTrue(report["errors"] or report["trace"]["stopped"])
                else:
                    self.assertFalse(any("unsupported" in e or "trace stops" in e for e in report["errors"]))
