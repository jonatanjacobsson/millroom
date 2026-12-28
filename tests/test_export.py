"""What leaves Millroom as a file or for the controller: checked by the hook, exact bytes, and never better than reviewed."""
import hashlib
import json
import unittest

from tests.core import ROOT, Server, folder, job_hook, program_from, server, standin
from tests.parts import PROFILE, TOOL, job, plate, pocket, profile, sheet

# The clamp stands inside the pocket. mill-review alone cannot see it.
CLAMP = [[40, 25, 0, 60, 45, 15]]


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


class Scratch(unittest.TestCase):
    """A server with the complete test profile."""

    def setUp(self):
        self.server = server()
        self.server.profile(PROFILE)

    def export(self, data):
        return self.server.api("/api/export", data)


class Hook(Scratch):
    def run_hook(self, data, source=None):
        return job_hook(source or program_from(data), data, PROFILE)[0]

    def test_hook_keeps_the_stricter_job_result(self):
        result = self.run_hook(job(shape=pocket(), fixtures=CLAMP))
        self.assertEqual(result["status"], "BLOCKED")
        self.assertEqual(result["mill_review"]["status"], "BLOCKED")
        self.assertIn("fixture 1", "\n".join(result["mill_review"]["errors"]))
        self.assertTrue(any("fixture 1" in f["message"] for f in result["mill_review"]["findings"]))

    def test_hook_clean_job_stays_manual_review(self):
        result = self.run_hook(job(shape=pocket()))
        self.assertEqual(result["status"], "MANUAL REVIEW", result["mill_review"]["errors"])
        self.assertTrue(result["job_check"]["ran"])

    def test_hook_blocks_when_job_check_cannot_run(self):
        data = job(shape=pocket(), tool={k: v for k, v in TOOL.items() if k != "stickout"})
        result = self.run_hook(data, source=program_from(job(shape=pocket())))
        self.assertEqual(result["status"], "BLOCKED")
        self.assertIn("tool.stickout", "\n".join(result["mill_review"]["errors"]))

    def test_hook_blocks_nc_that_is_not_the_job(self):
        result = self.run_hook(job(shape=pocket()), source=program_from(job(shape=pocket(x=31))))
        self.assertIn("NC differs", "\n".join(result["mill_review"]["errors"]))
        self.assertEqual(result["status"], "BLOCKED")


class Export(Scratch):
    def check(self, out):
        self.assertEqual(set(out), {"filename", "nc", "status", "sha256", "review"})
        self.assertEqual(out["sha256"], sha(out["nc"]))
        self.assertIn(out["status"], {"BLOCKED", "MANUAL REVIEW"})
        prefix = "BLOCKED-" if out["status"] == "BLOCKED" else "REVIEW-"
        self.assertTrue(out["filename"].startswith(prefix), out["filename"])
        self.assertRegex(out["filename"], r"^[A-Za-z0-9-]+\.nc$")
        self.assertFalse(out["review"]["authorized"])
        stored = self.server.root / out["review"]["out"] / "export.nc.draft.txt"
        self.assertEqual(hashlib.sha256(stored.read_bytes()).hexdigest(), out["sha256"])

    def test_clean_job(self):
        out = self.export({"job": plate()})
        self.assertFalse((self.server.root / "out/controller").exists())  # nothing kept for the controller
        self.check(out)
        self.assertEqual(out["status"], "MANUAL REVIEW", out["review"]["errors"])
        self.assertEqual(out["nc"], program_from(plate()))

    def test_blocked_job(self):
        out = self.export({"job": job(shape=pocket(), fixtures=CLAMP)})
        self.check(out)
        self.assertEqual(out["status"], "BLOCKED")
        self.assertTrue(out["review"]["findings"])

    def test_bare_nc_is_blocked_and_bytes_are_exact(self):
        nc = program_from(job(shape=pocket())).replace("\n", "\r\n")
        out = self.export({"nc": nc})
        self.check(out)
        self.assertEqual(out["nc"], nc)
        self.assertEqual(out["status"], "BLOCKED")
        self.assertEqual(out["review"]["missing"], ["job setup"])

    def test_request_errors(self):
        for data, message in (
            ({}, "exactly one of job or nc"),
            ({"job": {}, "nc": "M30"}, "exactly one"),
            ({"nc": " "}, "nc must"),
            ({"job": job(shape=sheet(parts=[{"x": 1}]))}, r"shape\.parts\[0\]\.y"),
        ):
            with self.subTest(message), self.assertRaisesRegex(ValueError, message):
                self.export(data)

    def test_route(self):
        status, out = self.server.ask("/api/export", {"job": plate()})
        self.assertEqual(status, 200)
        self.check(out)


class Review(Scratch):
    def test_manual_ui_review_runs_the_hook(self):
        result = self.server.api("/api/review", job(shape=pocket(), fixtures=CLAMP))
        self.assertEqual(result["report"]["status"], "BLOCKED")
        folder = self.server.root / result["hook"]["out"]
        self.assertEqual(result["hook"]["sha256"], sha(result["source"]))
        self.assertEqual((folder / "path.nc.draft.txt").read_text(), result["source"])
        self.assertTrue((folder / "hook.json").is_file())
        self.assertTrue(result["report"]["findings"])


class Http(Scratch):
    def test_export_and_errors_over_http(self):
        status, body = self.server.ask("/api/export", {"job": plate()})
        self.assertEqual(status, 200, body)
        self.assertEqual(body["sha256"], sha(body["nc"]))
        status, body = self.server.ask("/api/export", {"job": job(shape=pocket(depth=None))})
        self.assertEqual((status, body["error"]), (400, "Missing shape.depth"))

    def test_new_static_files_are_allowlisted(self):
        for name in ("draft.mjs", "export.mjs"):
            self.assertEqual(self.server.ask("/" + name), (200, (ROOT / "web" / name).read_bytes()))
        root = folder()
        (root / "web").mkdir()
        (root / "web/draft.mjs").write_text("export {}")
        (root / "web/private.txt").write_text("x")
        (root / "machine.json").write_text("{}")
        other = Server(root)
        self.addCleanup(other.stop)
        self.assertEqual(other.ask("/draft.mjs"), (200, b"export {}"))
        self.assertEqual(other.ask("/export.mjs")[0], 404)
        self.assertNotEqual(other.ask("/private.txt")[0], 200)


class Handoff(unittest.TestCase):
    def setUp(self):
        self.server = Server(profile=PROFILE)
        self.addCleanup(self.server.stop)
        self.base = self.server.root / "out/handoff"

    def request(self, data):
        report = self.server.api("/api/review", data)["report"]
        return {"job": data, "revision": report["revision"], "sha256": report["sha256"]}

    def prepare(self, data):
        return self.server.api("/api/handoff", data)

    def prepared(self):
        return self.base.exists() and any(self.base.iterdir())

    def test_prepare_operations_goes_through_the_hook(self):
        packet = self.prepare(self.request(plate()))
        folder = self.server.root / packet["folder"]
        hooked = json.loads((folder / "hook.json").read_text())
        self.assertEqual(hooked["status"], "MANUAL REVIEW")
        self.assertEqual(hooked["sha256"], packet["sha256"])
        self.assertEqual(sha((folder / packet["name"]).read_text()), packet["sha256"])

    def test_volume_counts_stock_not_spoilboard(self):
        expected = (40 * 30 - (4 - 3.141592653589793) * 9) * 4 + 4 * 3.141592653589793 * 9 * 10
        # the holes go 0.3 mm into the spoilboard, which is not counted: else the preparation is refused
        self.assertAlmostEqual(self.prepare(self.request(plate()))["removed"], expected, delta=1e-5 * expected)

    def test_refusals_give_the_reason(self):
        cases = [
            (job(shape=pocket(), fixtures=CLAMP), "Blocked review.*fixture 1"),
            (job(shape=profile(), breakthrough_allowance_mm=0), r"shape\.kind is profile"),
            (job(operations=[pocket(), pocket()]), "same as operations"),
            (job(operations=[pocket(), pocket(width=pocket()["width"] - 1)]), "cut areas overlap"),
            (job(shape=pocket(), synthetic=True), "job.synthetic"),
            (job(shape=pocket(), material="demo"), "material says"),
        ]
        for data, message in cases:
            with self.subTest(message), self.assertRaisesRegex(ValueError, message):
                self.prepare(self.request(data))
        with self.assertRaises(ValueError) as caught:
            self.prepare(self.request(job(shape=pocket(), fixtures=CLAMP)))
        self.assertTrue(caught.exception.detail["findings"])
        with self.assertRaisesRegex(ValueError, "Missing request field revision"):
            self.prepare({"job": job(shape=pocket())})
        self.assertFalse(self.prepared())

    def test_hook_refusal_leaves_no_prepared_folder(self):
        """The hook finds what the review of the job cannot: here a collision that a stand-in core reports."""
        found = {"id": "g1", "kind": "says_no", "part": "hook", "target": "stock", "severity": "collision", "count": 1, "lines": [[9, 9]]}
        core = standin({"result": "FINDINGS", "groups": [found], "not_checked": []})
        data = plate(tool={**TOOL, "shank": 6})
        request = self.request(data)
        self.assertTrue(self.prepare(request)["name"])  # nothing else stands in the way
        before = set(self.base.iterdir())
        self.server.stop()
        self.server = Server(self.server.root, env={"MILLROOM_CORE": core})
        self.addCleanup(self.server.stop)
        with self.assertRaisesRegex(ValueError, "hook · stock · says no"):
            self.prepare(request)
        self.assertEqual(set(self.base.iterdir()), before)


if __name__ == "__main__":
    unittest.main()
