import json
import unittest

from tests.core import ROOT, server


class Guide(unittest.TestCase):
    def test_links_and_actions(self):
        base = ROOT / "research/onefinity"
        sources = json.loads((base / "sources.json").read_text())
        used = set()
        for section in (base / "guide.md").read_text().split("\n## ")[1:]:
            title, refs, *lines = section.strip().splitlines()
            self.assertIn(" | ", title)
            self.assertTrue(refs.startswith("Sources: "))
            actions = [i for i, line in enumerate(lines) if line.startswith("- [ ] ")]
            self.assertGreaterEqual(len(actions), 3)
            for i in actions:
                action = lines[i][6:]
                self.assertTrue(action)
                self.assertLessEqual(len(action), 42)
                self.assertNotIn(". ", action)
                self.assertTrue(i + 1 < len(lines) and lines[i + 1].startswith("  "))
            for key in refs[9:].split():
                self.assertTrue(sources[key]["url"].startswith("https://"))
                used.add(key)
        self.assertEqual(used, set(sources))

    def test_help_keeps_its_notes_apart_from_the_machine_profile(self):
        source = (ROOT / "frontend/src/components/Identity.svelte").read_text()
        self.assertIn("millroom.controllerObservation", source)
        self.assertIn("They do not update the machine profile and never clear a machine blocker", source)
        evidence = (ROOT / "web/evidence.mjs").read_text()
        self.assertIn("millroom.f7.evidence", evidence)
        self.assertEqual(server().ask("/api/evidence")[0], 200)
        self.assertEqual(server().ask("/evidence.mjs"), (200, evidence.encode()))

    def test_the_illustrated_steps_are_served(self):
        for name in ("steps.mjs", "stepart.mjs"):
            self.assertEqual(server().ask("/" + name), (200, (ROOT / "web" / name).read_bytes()))
        self.assertIn("approves no program", (ROOT / "web/steps.mjs").read_text())
