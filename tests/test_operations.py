import hashlib
import re
import unittest

from tests.core import analyze, api, example, program_from, read
from tests.parts import CUT, HOLES, PROFILE, TOOL, circle, framed, job, plate, pocket, profile, sheet

BOTTOM = "Tip at or below stock bottom"


def review(j, cfg=PROFILE):
    return analyze(j, cfg)["report"]


def text(j, cfg=PROFILE):
    return "\n".join(review(j, cfg)["errors"])


def walk(source):
    """Yield (command, start, end) for each G0/G1/G2/G3 line."""
    pose = {}
    for line in source.splitlines():
        words = dict(re.findall(r"([XYZIJ])(-?[0-9.]+)", line.split("(")[0]))
        if not line.startswith(("G0 ", "G1 ", "G2 ", "G3 ")):
            continue
        end = pose | {k: float(v) for k, v in words.items() if k in "XYZ"}
        yield line, pose, end
        pose = end


class Operations(unittest.TestCase):
    def test_plate_with_pocket_and_four_holes_is_one_program(self):
        result = analyze(plate(), PROFILE)
        source, report = result["source"], result["report"]
        self.assertEqual(report["status"], "MANUAL REVIEW", report["errors"])
        self.assertTrue(report["trace"]["complete"])
        lines = source.splitlines()
        for word in ("M5", "M30", "G21 G90 G17 G54"):
            self.assertEqual(lines.count(word), 1, word)
        self.assertEqual(lines.index("M30"), len(lines) - 1)
        self.assertEqual(
            report["insight"]["extents_mm"],
            {"X": [8.0, 92.0], "Y": [8.0, 62.0], "Z": [-10.3, 5.0]},
        )
        deepest = {
            (end["X"], end["Y"])
            for command, _, end in walk(source)
            if command.startswith("G1") and end.get("Z") == -10.3
        }
        self.assertEqual(deepest, {(float(x), float(y)) for x, y in HOLES})
        first = source.split("(OP 2 OF 5")[0]
        cut = [e for c, _, e in walk(first) if c.startswith("G1") and e.get("Z") == -4]
        self.assertEqual((min(e["X"] for e in cut), max(e["X"] for e in cut)), (33.0, 67.0))
        self.assertEqual((min(e["Y"] for e in cut), max(e["Y"] for e in cut)), (23.0, 47.0))
        order = [line for line in lines if line.startswith("(OP ")]
        self.assertEqual(order[0], "(OP 1 OF 5 - pocket - pocket)")
        self.assertEqual(order[4], "(OP 5 OF 5 - circle - hole 4)")
        self.assertEqual(program_from(plate()), source)

    def test_transitions_stay_at_the_highest_clearance(self):
        ops = [pocket(clearance=12), circle(8, 8, depth=4)]
        source = program_from(job(operations=ops))
        second = source.split("(OP 2 OF 2 - circle)\n")[1].splitlines()
        self.assertEqual(second[:2], ["G0 Z12", "G0 X8 Y8"])

    def test_single_shape_output_is_unchanged(self):
        expected = {
            "setup": "16b5efad3683",
            "pocket": "39ce02343233",
            "circle": "2bfd00f9b1b5",
            "rectangle": "5360415a77b6",
        }
        for name, digest in expected.items():
            data = read("examples/setup.json") if name == "setup" else example(name) if name != "rectangle" else read("examples/setup.json") | {"rectangle": read("examples/rectangle.json")}
            raw = program_from(data | {"vacuum": False}).encode()
            self.assertEqual(hashlib.sha256(raw).hexdigest()[:12], digest, name)

    def test_name_cannot_inject_program_lines(self):
        source = program_from(job(operations=[pocket(name="a)\nG0 Z-50 (;")]))
        self.assertNotIn("\nG0 Z-50", source)
        self.assertNotIn("trace stops", text(job(operations=[pocket(name="a)\nG0 Z-50 (;")])))

    def test_errors_name_the_field(self):
        cases = [
            (job(operations=[]), "operations must be a list"),
            (job(operations=[pocket(), pocket(depth=-1)]), r"operations\[1\]\.depth"),
            (job(operations=[pocket(kind="slot")]), r"operations\[0\]\.kind"),
            (job(shape={k: v for k, v in pocket().items() if k != "width"}), "shape.width"),
            (job(shape=pocket(rpm=8000.5)), "shape.rpm"),
            (job(shape=pocket(stepover=7)), "shape.stepover"),
            (job(shape=circle(8, 8, diameter=4)), "shape.diameter"),
            (job(rectangle={"x": 1}), "rectangle.y"),
            (job(shape=pocket(), stock=[0, 0, -10, 100]), "stock needs"),
            (job(shape=pocket(), fixtures=[[0, 0, 0, 0, 1, 1]]), r"fixtures\[0\]"),
            (job(shape=pocket(), material=None), "material is required"),
            (job(shape=pocket(), tool=TOOL | {"flute": -1}), "tool.flute"),
            (job(shape=pocket(), operations=[pocket()]), "shape, operations"),
        ]
        for data, message in cases:
            with self.subTest(message), self.assertRaisesRegex(ValueError, message):
                analyze(data, PROFILE)
        without = job(shape=pocket())
        del without["stock"]
        with self.assertRaisesRegex(ValueError, "Missing job field stock"):
            analyze(without, PROFILE)
        with self.assertRaisesRegex(ValueError, "tool.name"):
            api("/api/tools", {})

    def test_findings_group_line_ranges_and_keep_raw_list(self):
        report = review(job(shape=pocket(depth=10, stepdown=5)))
        self.assertGreater(len(report["errors"]), 3)
        group = next(g for g in report["findings"] if g["message"].startswith(BOTTOM))
        self.assertEqual(group["count"], sum(BOTTOM in e for e in report["errors"]))
        self.assertRegex(group["lines"], r"^L\d+-\d+")


class Geometry(unittest.TestCase):
    def test_features_outside_stock_are_blocked(self):
        cases = [
            (job(shape=pocket(x=70)), "shape.x/width"),
            (job(shape=circle(2, 30, depth=4)), "shape.x/diameter"),
            (job(shape=dict(x=2, y=10, width=40, height=30, depth=2, **CUT)), "shape.x/width"),
            (job(rectangle=dict(x=10, y=50, width=40, height=30, depth=2, **CUT)), "rectangle.y/height"),
            (job(shape=profile(x=3, depth=4)), "shape.x/width"),
            (job(operations=[pocket(), pocket(y=60)]), r"operations[1].y/height"),
            (job(shape=sheet(parts=[dict(x=45, y=12, width=60, height=40)])), "shape.parts[0].x/width"),
        ]
        for data, field in cases:
            with self.subTest(field):
                report = review(data)
                self.assertEqual(report["status"], "BLOCKED")
                self.assertTrue(
                    any(e.startswith(field) and "outside stock" in e for e in report["errors"]),
                    report["errors"],
                )
        self.assertNotIn("outside stock", text(job(shape=pocket(x=60))))

    def test_overlapping_sheet_parts_and_profiles_are_blocked(self):
        big = [0, 0, -10, 300, 120, 0]
        a = dict(x=12, y=12, width=60, height=40)
        for gap, bad in ((-10, True), (5.9, True), (6, False)):
            b = a | {"x": 72 + gap}
            errors = text(job(stock=big, shape=sheet(parts=[a, b])))
            self.assertEqual("shape.parts[1] overlaps shape.parts[0]" in errors, bad, gap)
        errors = text(job(stock=big, operations=[profile(), profile(x=50)]))
        self.assertIn("operations[1] overlaps operations[0]", errors)

    def test_sheet_thickness_and_hole_position(self):
        self.assertIn("shape.thickness", text(job(stock=[0, 0, -12, 100, 70, 0], shape=sheet())))
        part = dict(x=12, y=12, width=60, height=40, holes=[{"x": 80, "y": 22}])
        self.assertIn("shape.parts[0].holes[0].x/y", text(job(shape=sheet(parts=[part]))))

    def test_hole_diameter_the_drill_cycle_cannot_make_is_rejected(self):
        shape = sheet()
        self.assertIn("G81", program_from(job(shape=shape)))
        shape["parts"][0]["holes"][0]["diameter"] = 12
        with self.assertRaisesRegex(ValueError, r"shape\.parts\[0\]\.holes\[0\]\.diameter"):
            program_from(job(shape=shape))
        with self.assertRaisesRegex(ValueError, r"operations\[0\]\.parts\[0\]\.holes"):
            analyze(job(operations=[shape]), PROFILE)

    def test_drill_retract_plane_is_the_stated_clearance(self):
        source = program_from(job(shape=sheet(clearance=7)))
        self.assertRegex(source, r"G99 G81 .* R7\.0 F90\.0")
        self.assertNotIn(
            "rapid below clearance",
            text(job(shape=sheet(), breakthrough_allowance_mm=0.4)),
        )

    def test_every_pass_below_the_tab_top_keeps_the_tab(self):
        # Three passes go below the tab top at Z-7. None may cut the tab.
        for source in (
            program_from(job(shape=profile(stepdown=1))),
            program_from(job(shape=sheet(stepdown=1, parts=[dict(x=20, y=20, width=40, height=30)]))),
        ):
            over_tab = [
                end["Z"]
                for command, start, end in walk(source)
                if command.startswith("G1 X")
                and start.get("Y") == end.get("Y") == 17
                and min(start["X"], end["X"]) < 40 < max(start["X"], end["X"])
            ]
            self.assertTrue(over_tab)
            self.assertGreaterEqual(min(over_tab), -7)
            self.assertEqual(over_tab.count(-7), len(over_tab) - 6)

    def test_profile_contour_tabs_and_limits(self):
        source = program_from(job(shape=profile()))
        report = review(job(shape=profile(), breakthrough_allowance_mm=0))
        self.assertEqual(report["status"], "MANUAL REVIEW", report["errors"])
        self.assertEqual(report["insight"]["extents_mm"]["X"], [17.0, 63.0])
        self.assertEqual(report["insight"]["extents_mm"]["Y"], [17.0, 53.0])
        self.assertIn("G1 Z-7.0", source)
        self.assertNotIn("SYNTHETIC", source)
        # Through cut with spoilboard depth: tab thickness still measured from stock bottom.
        self.assertIn("G1 Z-7.0", program_from(job(shape=profile(depth=10.3))))
        for change, field in (
            ({"tab_width": 6}, "shape.tab_width"),
            ({"tab_height": 10}, "shape.tab_height"),
            ({"tabs": 1}, "shape.tabs"),
            ({"width": 5}, "shape.width"),
            ({"width": 8, "height": 8}, "shape.tab_width"),
        ):
            with self.subTest(field), self.assertRaisesRegex(ValueError, field):
                program_from(job(shape=profile(**change)))
        self.assertNotIn("G1 Z-7.0", program_from(job(shape=profile(tabs=False))))


def around(*operations, **top):
    """Operations around one 40 x 30 part from X20..60, Y20..50."""
    return job(stock=[0, 0, -10, 100, 90, 0], operations=list(operations), **top)


def slot(x, y, width, height):
    return dict(x=x, y=y, width=width, height=height, depth=2, **CUT)


class ProfileOrderAndCrossing(unittest.TestCase):
    AFTER = "comes after"
    CROSS = "crosses the cut path and tabs of"

    def conflicts(self, data):
        return [e for e in review(data)["errors"] if self.AFTER in e or self.CROSS in e]

    def test_plate_with_pocket_holes_and_final_profile_is_one_program(self):
        result = analyze(framed(), PROFILE)
        report, lines = result["report"], result["source"].splitlines()
        self.assertEqual(report["status"], "MANUAL REVIEW", report["errors"])
        self.assertEqual((lines.count("M5"), lines.count("M30")), (1, 1))
        self.assertEqual(
            [line for line in lines if line.startswith("(OP ")][-1],
            "(OP 6 OF 6 - profile - outline)",
        )
        self.assertEqual(report["insight"]["extents_mm"]["X"], [7.0, 113.0])
        self.assertEqual(report["insight"]["extents_mm"]["Y"], [7.0, 83.0])

    def test_features_after_the_profile_inside_the_part_are_blocked(self):
        inner = [
            pocket(x=30, y=25, width=20, height=20, depth=2),
            circle(40, 35, depth=4),
            slot(30, 25, 20, 20),
            dict(slot(30, 25, 20, 20), kind="rectangle"),
        ]
        for feature in inner:
            kind = feature.get("kind", "rectangle")
            late = around(profile(name="lid", depth=4), feature | {"name": "late"})
            errors = self.conflicts(late)
            self.assertEqual(len(errors), 1, errors)
            self.assertIn(f'operations[1] {kind} "late" comes after operations[0] profile "lid"', errors[0])
            self.assertIn("list operations[1] before operations[0]", errors[0])
            self.assertEqual(review(late)["status"], "BLOCKED")
            self.assertEqual(self.conflicts(around(feature, profile(depth=4))), [])
            # Nothing is reordered: the program keeps the listed order.
            self.assertIn("(OP 2 OF 2 - " + kind, program_from(late))

    def test_sheet_parts_free_their_inside_too(self):
        part = dict(x=20, y=20, width=40, height=30)
        errors = self.conflicts(around(sheet(parts=[part]), circle(40, 35, depth=4)))
        self.assertEqual(len(errors), 1)
        self.assertIn("after operations[0].parts[0] sheet part", errors[0])

    def test_cuts_into_the_contour_or_tabs_are_blocked_in_any_order(self):
        cases = [
            pocket(x=50, y=25, width=20, height=20, depth=2),
            pocket(x=10, y=10, width=70, height=60, depth=1),
            circle(60, 35, depth=4),
            circle(66, 35, diameter=8, depth=4),
            slot(23.5, 10, 0.5, 60),
            slot(17, 17, 46, 36),
        ]
        for feature in cases:
            kind = feature.get("kind", "rectangle")
            for order, at in (((feature, profile()), 0), ((profile(), feature), 1)):
                errors = self.conflicts(around(*order, breakthrough_allowance_mm=0))
                self.assertEqual(len(errors), 1, (feature, errors))
                self.assertIn(f"operations[{at}] {kind} {self.CROSS} operations[{1 - at}] profile", errors[0])

    def test_cuts_clear_of_the_contour_are_allowed(self):
        clear = [
            pocket(x=20, y=20, width=40, height=30, depth=2),  # flush with the outline
            circle(69, 35, depth=4),  # touches the outer edge of the contour
            circle(23, 23, depth=4),
            slot(11, 11, 58, 48),  # groove around the part, outside its contour
        ]
        for feature in clear:
            self.assertEqual(self.conflicts(around(feature, profile())), [], feature)

    def test_rounded_corners_are_followed(self):
        rounded = profile(radius=8)
        # Flush in the square corner of the part, but over the rounded contour.
        self.assertTrue(self.conflicts(around(circle(23, 23, depth=4), rounded)))
        self.assertFalse(self.conflicts(around(circle(30, 30, depth=4), rounded)))
        # A round pocket fitting inside the radius stays clear of the contour.
        self.assertFalse(self.conflicts(around(circle(28, 28, diameter=16, depth=4), rounded)))
        self.assertTrue(self.conflicts(around(circle(28, 28, diameter=16.1, depth=4), rounded)))

    def test_cuts_of_the_shape_kinds_that_spoil_each_other_are_found(self):
        round_ = {"kind": "contour", "x": 50, "y": 35, "diameter": 40, "depth": 10, **CUT}
        hole = {"kind": "area", "x": 50, "y": 35, "diameter": 16, "depth": 3, "stepover": 2, **CUT}
        for ops, words in [
            ([hole, round_], ""),
            ([round_, hole], "comes after"),
            ([{**round_, "depth": 5}, hole], ""),  # a groove, the part does not come loose
            ([round_, round_], "same as operations[0]"),
            ([{**round_, "x": 30}, {**round_, "x": 72}], "between them"),
            ([{**hole, "diameter": None, "points": [[20, 20], [60, 20], [60, 30], [35, 21], [20, 40]]}], "narrower than the cutter"),
        ]:
            ops = [{k: v for k, v in o.items() if v is not None} for o in ops]
            found = [e for e in review(job(operations=ops))["errors"] if e.startswith("operations[")]
            with self.subTest(words=words):
                self.assertEqual(bool(found), bool(words), found)
                self.assertIn(words, "\n".join(found))

    def test_findings_reach_export_and_hook(self):
        out = framed(circle(60, 40, depth=4, name="late"))
        report = review(out)
        self.assertEqual(report["status"], "BLOCKED")
        self.assertTrue(any('"late" comes after' in f["message"] for f in report["findings"]))


class Breakthrough(unittest.TestCase):
    def through(self, depth=10.3, **extra):
        return job(shape=circle(30, 30, depth=depth), **extra)

    def test_without_the_field_through_cuts_are_blocked(self):
        for depth in (10, 10.3):
            report = review(self.through(depth))
            self.assertEqual(report["status"], "BLOCKED")
            self.assertTrue(
                any(BOTTOM in e and "breakthrough_allowance_mm" in e for e in report["errors"])
            )
        self.assertIn(BOTTOM, text(self.through(breakthrough_allowance_mm=None)))
        self.assertIn(BOTTOM, text(job(shape=sheet(breakthrough=0.4))))

    def test_within_passes_and_beyond_blocks(self):
        for depth, allowance in ((10, 0), (10.3, 0.3), (10.3, 1)):
            report = review(self.through(depth, breakthrough_allowance_mm=allowance))
            self.assertEqual(report["status"], "MANUAL REVIEW", report["errors"])
        report = review(self.through(breakthrough_allowance_mm=0.2))
        self.assertEqual(report["status"], "BLOCKED")
        self.assertIn(f"{BOTTOM} beyond breakthrough_allowance_mm", "\n".join(report["errors"]))

    def test_other_checks_stay(self):
        allow = {"breakthrough_allowance_mm": 5}
        self.assertIn("fixture 1", text(self.through(fixtures=[[27, 27, 0, 33, 33, 15]], **allow)))
        self.assertIn("too deep (lowest_tip_z_mm)", text(self.through(13.5, **allow)))
        self.assertIn("Unfluted shank", text(self.through(13, **allow)))
        self.assertIn(
            "clearance_z_mm", text(job(shape=circle(30, 30, clearance=3), **allow))
        )

    def test_value_must_be_a_number(self):
        for bad in (-1, "1", True, [1]):
            with self.subTest(bad), self.assertRaisesRegex(ValueError, "breakthrough_allowance_mm"):
                analyze(self.through(breakthrough_allowance_mm=bad), PROFILE)

    def test_first_deep_move_of_a_source_program_is_checked(self):
        data = job(source="G21 G90 G17 G54\nG0 X10 Y10 Z-20\nG0 Z5\nM30\n")
        self.assertIn(f"L2 {BOTTOM}", text(data))


if __name__ == "__main__":
    unittest.main()
