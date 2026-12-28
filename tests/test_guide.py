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
        renderer = (ROOT / "web/guide.mjs").read_text()
        self.assertIn('append(text, "strong", action)', renderer)
        self.assertIn("guideWhy", renderer)

    def test_millroom_hosts_guide_on_f7(self):
        html = (ROOT / "web/index.html").read_text()
        self.assertIn('id="guide"', html)
        self.assertIn("F7 · Field guide", html)
        self.assertNotIn('href="/guide"', html)
        self.assertIn("Field guide", (ROOT / "web/app.mjs").read_text())

    def test_f7_records_controller_identity_locally(self):
        renderer = (ROOT / "web/guide.mjs").read_text()
        html = (ROOT / "web/index.html").read_text()
        css = (ROOT / "web/panel.css").read_text()
        self.assertIn("millroom.controllerObservation", renderer)
        self.assertIn("identitySerial", renderer)
        self.assertIn("identityFirmware", renderer)
        self.assertIn("identityLevel", renderer)
        self.assertIn("identityLua", renderer)
        self.assertIn("localStorage.setItem(OBS_KEY", renderer)
        self.assertIn("do not update F1 or machine.json", renderer)
        self.assertNotIn("/api/profile", renderer.split("mountIdentityRecord")[0])
        self.assertNotIn('api("profile"', renderer)
        self.assertIn("Controller identity notes stay in", html)
        self.assertIn("never clears a machine blocker", html)
        self.assertIn("#guide .guideRecord", css)
        self.assertIn("min-height: 48px", css)

    def test_f7_checks_collect_recorded_values(self):
        renderer = (ROOT / "web/guide.mjs").read_text()
        evidence = (ROOT / "web/evidence.mjs").read_text()
        html = (ROOT / "web/index.html").read_text()
        css = (ROOT / "web/panel.css").read_text()
        self.assertIn('placeholder = "Missing"', renderer)
        self.assertIn("Recorded value", renderer)
        self.assertIn('append(text, "strong", action)', renderer)
        self.assertIn("saveEvidence(\"f7\"", renderer)
        self.assertIn("millroom.f7.evidence", evidence)
        self.assertIn("/api/evidence", evidence)
        self.assertIn("Empty fields stay Missing", html)
        self.assertIn("never clears a machine blocker", html)
        self.assertIn("#guide .guideEvidence", css)
        self.assertEqual(server().ask("/api/evidence")[0], 200)
        self.assertEqual(server().ask("/evidence.mjs"), (200, evidence.encode()))

    def test_f7_opens_with_illustrated_steps(self):
        html = (ROOT / "web/index.html").read_text()
        self.assertLess(html.index('id="steps"'), html.index('id="guideAll"'))
        for name in ("steps.mjs", "stepart.mjs"):
            self.assertEqual(server().ask("/" + name), (200, (ROOT / "web" / name).read_bytes()))
        self.assertIn("approves no program", (ROOT / "web/steps.mjs").read_text())
