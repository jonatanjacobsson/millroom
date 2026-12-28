"""The Svelte app under /next/ and the files both front ends share."""

import re
import unittest
import urllib.error
import urllib.request

from tests.core import ROOT, Server, folder, server


class NextApp(unittest.TestCase):
    def setUp(self):
        self.root = folder()
        (self.root / "web/next/assets").mkdir(parents=True)
        (self.root / "web/next/index.html").write_text("new app")
        (self.root / "web/next/assets/index.js").write_text("run()")
        (self.root / "web/next/assets/notes.txt").write_text("no type for this")
        (self.root / "web/panel.css").write_text("old app")
        (self.root / "machine.json").write_text("{}")
        self.server = Server(self.root)
        self.addCleanup(self.server.stop)

    def get(self, path):
        try:
            with urllib.request.urlopen(self.server.url + path) as r:
                return r.status, r.headers.get_content_type(), r.read()
        except urllib.error.HTTPError as e:
            e.close()
            return e.code, None, None

    def test_serves_the_build(self):
        self.assertEqual(self.get("/next/"), (200, "text/html", b"new app"))
        self.assertEqual(self.get("/next"), (200, "text/html", b"new app"))
        self.assertEqual(self.get("/next/assets/index.js"), (200, "text/javascript", b"run()"))

    def test_is_the_start_page_and_the_old_app_stays(self):
        (self.root / "web/index.html").write_text("old page")
        self.assertEqual(self.get("/"), (200, "text/html", b"new app"))
        self.assertEqual(self.get("/old"), (200, "text/html", b"old page"))
        (self.root / "web/next/index.html").unlink()
        self.assertEqual(self.get("/"), (200, "text/html", b"old page"))

    def test_never_leaves_the_build_folder(self):
        for path in ("../panel.css", "../../machine.json", "assets/../../panel.css", "..%2f..%2fmachine.json",
                     "assets", "assets/", "assets/notes.txt", "missing.js", "//panel.css"):
            self.assertEqual(self.get("/next/" + path)[0], 404, path)


class SharedViewer(unittest.TestCase):
    def test_the_page_has_what_other_scripts_look_for(self):
        # deploy_millroom.sh rolls back without the name; screenshot_preview waits for the footer.
        self.assertIn("MILLROOM", (ROOT / "frontend/index.html").read_text())
        app = (ROOT / "frontend/src/App.svelte").read_text()
        self.assertIn("<footer data-title=", app)
        self.assertIn("data-ready=", app)

    def test_viewer_does_not_look_up_page_elements(self):
        source = (ROOT / "web/machine.mjs").read_text()
        self.assertIsNone(re.search(r"\bdocument\b|\$\(\"", source))

    def test_every_module_the_old_app_imports_is_served(self):
        for file in (ROOT / "web").glob("*.mjs"):
            for name in re.findall(r"(?:from|import\()\s*\"\./([\w./-]+)\"", file.read_text()):
                self.assertEqual(server().ask("/" + name)[0], 200, f"{file.name} imports {name}")
            for name in re.findall(r"new Worker\(\"/([\w./-]+)\"", file.read_text()):
                self.assertEqual(server().ask("/" + name)[0], 200, f"{file.name} starts {name}")


if __name__ == "__main__":
    unittest.main()
