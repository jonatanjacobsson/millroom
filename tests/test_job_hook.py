import hashlib
import json
import unittest

from tests.core import ROOT, call_tool, folder, job_hook, program_from, run, server, standin
from tests.test_validate_loop import GROUP


class JobHook(unittest.TestCase):
    def setUp(self):
        self.job = json.loads((ROOT / "examples/setup.json").read_text())

    def test_small_job_validates_then_reviews_matching_digest(self):
        raw = program_from(self.job).encode()
        result, made = job_hook(raw, self.job)
        nc = made / "path.nc.draft.txt"
        digest = hashlib.sha256(nc.read_bytes()).hexdigest()
        validation = json.loads((made / "validation.json").read_text())
        review = json.loads((made / "mill-review" / "review.json").read_text())
        self.assertTrue(result["validated"])
        self.assertTrue(result["reviewed"])
        self.assertTrue(validation["nc"]["parsed"])
        self.assertEqual(validation["sha256"], digest)
        self.assertEqual(review["sha256"], digest)
        self.assertEqual(result["sha256"], digest)
        self.assertEqual(result["mill_review"]["sha256"], digest)
        self.assertIn(result["status"], {"BLOCKED", "MANUAL REVIEW"})
        self.assertFalse(result["authorized"])
        self.assertTrue(result["missing"])
        self.assertIn("cannot authorize machining", result["note"])

    def test_missing_setup_stays_explicit(self):
        rectangle = json.loads((ROOT / "examples/rectangle.json").read_text())
        result, _ = job_hook(program_from(self.job), {"rectangle": rectangle})
        missing = result["validation"]["job_missing"]
        self.assertNotIn("fixtures", missing)  # the operator places clamps at the machine
        for key in ("material", "stock", "tool"):
            self.assertIn(key, missing)
        self.assertEqual(result["status"], "BLOCKED")
        self.assertFalse(result["authorized"])

    def test_mill_create_cli_runs_hook(self):
        out = folder() / "draft"
        proc = run("mill", "draft", ROOT / "examples/setup.json", "--profile", ROOT / "machine.json", "--out", out)
        self.assertIn(proc.returncode, (0, 2))
        nc = out / "path.nc.draft.txt"
        digest = hashlib.sha256(nc.read_bytes()).hexdigest()
        validation = json.loads((out / "validation.json").read_text())
        review = json.loads((out / "review.json").read_text())
        self.assertTrue(validation["nc"]["parsed"])
        self.assertEqual(validation["sha256"], digest)
        self.assertEqual(review["sha256"], digest)
        self.assertIn(review["status"], {"BLOCKED", "MANUAL REVIEW"})

    def test_mcp_draft_and_run_job_run_hook(self):
        drafted = call_tool("draft_nc", {"synthetic": True})
        self.assertTrue(drafted["drafted"])
        validation = json.loads((server().root / drafted["out"] / "validation.json").read_text())
        self.assertTrue(validation["nc"]["parsed"])
        digest = hashlib.sha256(drafted["source"].encode()).hexdigest()
        self.assertEqual(validation["sha256"], digest)
        self.assertEqual(drafted["mill_review"]["sha256"], digest)
        ran = call_tool("run_job", {"synthetic": True, "preview": False})
        self.assertTrue(ran["drafted"])
        self.assertTrue(json.loads((server().root / ran["out"] / "validation.json").read_text())["nc"]["parsed"])
        self.assertEqual(ran["mill_review"]["sha256"], hashlib.sha256(ran["source"].encode()).hexdigest())
        self.assertIn(ran["status"], {"BLOCKED", "MANUAL REVIEW"})

    def test_agent_hook_reviews_created_nc(self):
        raw = program_from(self.job).encode()
        out = server().root / "out/hook-test-agent"
        out.mkdir(parents=True, exist_ok=True)
        nc = out / "created.nc"
        nc.write_bytes(raw)
        proc = run("agent-hook", stdin=json.dumps({"file_path": str(nc), "hook_event_name": "afterFileEdit"}))
        self.assertEqual(proc.returncode, 0, proc.stderr)
        body = json.loads(proc.stdout)
        self.assertFalse(body["authorized"])
        self.assertTrue(body["results"])
        item = body["results"][0]
        digest = hashlib.sha256(raw).hexdigest()
        self.assertEqual(item["sha256"], digest)
        self.assertIn(item["status"], {"BLOCKED", "MANUAL REVIEW"})
        self.assertIn("cannot authorize machining", body["additional_context"])

    def test_backend_validation_replaces_clearance_and_is_not_repeated(self):
        raw = program_from(self.job)
        job = json.loads(json.dumps(self.job))
        job["tool"]["shank"] = 6
        core = standin({"result": "FINDINGS", "groups": [GROUP], "not_checked": []})
        result, _ = job_hook(raw, job, env={"MILLROOM_CORE": core})
        step = result["clearance"]
        self.assertEqual(step["source"], "validate")
        self.assertEqual(step["status"], "FINDINGS")
        self.assertEqual(len([e for e in result["mill_review"]["errors"] if "collision: flutes" in e]), 1)
        self.assertEqual(result["status"], "BLOCKED")
        self.assertFalse(step["authorizes_machining"])
        core = standin({"result": "CLEAN", "groups": [], "not_checked": []}, seconds=5)
        step = job_hook(raw, job, env={"MILLROOM_CORE": core, "MILLROOM_VALIDATE_WAIT_S": 0.3})[0]["clearance"]
        self.assertIn("still running", step["reason"])
        self.assertEqual((step["status"], step["ran"]), ("NOT CHECKED", False))


if __name__ == "__main__":
    unittest.main()
