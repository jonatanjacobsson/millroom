"""What F5's chat used to do, now asked for through the MCP tools."""

import json
import unittest

from tests.core import NEEDS_LUA, ROOT, call_tool, server


class Harness(unittest.TestCase):
    def setUp(self):
        self.job = json.loads((ROOT / "examples/setup.json").read_text())

    def ask(self, brief, **args):
        return call_tool("run_job", dict(args, brief=brief, preview=False))

    def assert_reviewed(self, result):
        self.assertTrue(result["drafted"], result.get("missing"))
        self.assertIn(result["status"], ("BLOCKED", "MANUAL REVIEW"))
        saved = json.loads((server().root / result["mill_review"]["out"] / "review.json").read_text())
        self.assertEqual(saved["sha256"], result["mill_review"]["sha256"])
        self.assertEqual(saved["status"], result["status"])
        self.assertRegex(result["source"], "G21 G90 G17 (G40 )?G54")

    @NEEDS_LUA
    def test_example_groove_is_labelled(self):
        for generator in ("python", "lua"):
            with self.subTest(generator):
                result = self.ask(
                    "Draft the isolated synthetic example rectangular centerline groove",
                    generator=generator,
                )
                self.assert_reviewed(result)
                self.assertTrue(result["synthetic"])
                self.assertIn("Synthetic", result["label"])
                self.assertEqual(result["job"].get("generator") == "lua", generator == "lua")

    def test_lua_generator_refuses_other_shapes(self):
        with self.assertRaisesRegex(ValueError, "rectangular centerline groove"):
            self.ask("make an example toolbox 300x150x100", generator="lua")

    def test_toolbox_example_drafts_nested_sheet(self):
        for brief in (
            "make an example toolbox 300x150x100",
            "gör ett exempel på en verktygslåda, 30cm lång, 15cm bred, 10cm djup och ett handtag.",
        ):
            with self.subTest(brief):
                result = self.ask(brief)
                self.assert_reviewed(result)
                self.assertTrue(result["synthetic"])
                self.assertIn("SYNTHETIC EXAMPLE ONLY", result["source"])
                self.assertIn("G81", result["source"])
                self.assertIn("shape", result["job"])

    def test_part_brief_drafts_all_operations_in_one_reviewed_program(self):
        result = self.ask(
            "100x70x10 plate with centered 40x30x4 pocket and four 6 mm corner holes "
            "8 mm from the edges, through, 0.5 mm into the spoilboard",
            job={k: self.job[k] for k in ("material", "tool", "fixtures")},
        )
        self.assert_reviewed(result)
        self.assertEqual(
            [op["kind"] for op in result["job"]["operations"]], ["pocket"] + ["circle"] * 4
        )
        self.assertEqual(result["job"]["breakthrough_allowance_mm"], 0.5)
        self.assertIn("Z-10.5 ", result["source"])

    def test_incomplete_part_asks_and_drafts_nothing(self):
        result = self.ask("100x70x10 plate with centered 40x30x4 pocket and four 6 mm corner holes")
        self.assertEqual(result["status"], "NEEDS INPUT")
        self.assertFalse(result["drafted"])
        self.assertIn("inset", json.dumps(result["missing"]))

    def test_history_carries_the_part_and_a_correction_wins(self):
        first = "A 100x70x10 aluminium plate with a 40x30 pocket 4 mm deep in the middle"
        change = "make it 6 mm deep, pocket 50x35"
        result = self.ask(
            change,
            job={k: self.job[k] for k in ("material", "tool", "fixtures")},
            history=[{"role": "user", "content": first}, {"role": "user", "content": change}],
        )
        self.assertTrue(result["drafted"], result.get("missing"))
        shape = result["job"]["shape"]
        self.assertEqual(
            (shape["x"], shape["y"], shape["width"], shape["height"], shape["depth"]),
            (25, 17.5, 50, 35, 6),
        )

    @NEEDS_LUA
    def test_lua_draft_is_checked_and_not_run(self):
        result = call_tool("draft_lua_app", {"button": 16})
        self.assertTrue(result["lua_check"]["syntax"])
        self.assertIn("092-Graphical Interface - Action Button 16", result["event"])
        self.assertFalse(result["executed"])
        self.assertFalse(result["installed"])
        self.assertFalse(call_tool("lua_check", {"source": "local = 1"})["syntax"])
        self.assertIn(result["event"], json.dumps(call_tool("lua_events", {})))

    def test_rejects_unsafe_lua(self):
        with self.assertRaises(ValueError):
            call_tool("draft_lua_app", {"kind": "custom", "source": 'os.execute("x")'})

    def test_only_listed_documents_are_readable(self):
        self.assertIn("text", call_tool("read_doc", {"path": "docs/prompts.md"}))
        with self.assertRaisesRegex(ValueError, "allowlist"):
            call_tool("read_doc", {"path": "private/x"})


if __name__ == "__main__":
    unittest.main()
