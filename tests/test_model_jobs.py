"""The model loop as an agent starts and follows it: the MCP tools run_model and model_status."""
import json
import time
import unittest

from tests.core import call_tool, folder, project
from tests.test_carve_job import prepare


class ModelJobs(unittest.TestCase):
    def setUp(self):
        self.root = project()
        self.loops = folder()

    def tool(self, name, **arguments):
        return call_tool(name, arguments, root=self.root, env={"MILLROOM_LOOP_DIR": self.loops})

    def test_start_returns_at_once_with_an_id_and_the_loop_goes_on(self):
        prepare("Bar 1", root=self.root)
        out = self.tool("run_model", plan=json.loads((self.root / "plan.json").read_text()), rounds=1)
        self.assertEqual((out["started"], out["id"], out["status"]), (True, "Bar1", "running"))
        self.assertFalse(out["authorizes_machining"])
        self.assertFalse((self.loops / "Bar1/result.json").exists())
        self.assertEqual(self.tool("model_status", id="Bar1")["status"], "running")
        until = time.monotonic() + 100
        while (now := self.tool("model_status", id="Bar1"))["status"] == "running" and time.monotonic() < until:
            time.sleep(0.2)
        self.assertEqual((now["status"], now["round_count"]), ("finished", 1), now)
        self.assertIn(now["answer"], ("NEEDS DECISION", "NOT SOLVED"))

    def test_no_plan_asks(self):
        out = self.tool("run_model")
        self.assertEqual((out["status"], out["started"]), ("NEEDS INPUT", False))

    def state(self, state, **files):
        folder = self.loops / "Skull1"
        folder.mkdir()
        (folder / "state.json").write_text(json.dumps(state))
        for name, content in files.items():
            (folder / name.replace("_", ".")).write_text(content)

    def test_status_of_a_finished_loop_has_answer_and_questions(self):
        self.state({"done": True, "status": "done", "rounds": [{"round": 1, "findings": 5, "deviation_mm": 0.1, "kept": True},
                                                               {"round": 2, "findings": 0, "deviation_mm": 0.1, "kept": True}]},
                   result_json=json.dumps({"answer": "NEEDS DECISION", "reason": "x", "best_round": 2, "authorizes_machining": False,
                                           "questions": [{"id": "deviation", "choices": ["a", "b"]}]}))
        out = self.tool("model_status", id="Skull1")
        self.assertEqual((out["status"], out["answer"], out["round_count"]), ("finished", "NEEDS DECISION", 2))
        self.assertEqual(out["questions"][0]["choices"], ["a", "b"])

    def test_dead_loop_without_answer_is_interrupted_never_clean(self):
        self.state({"done": False, "status": "running", "rounds": []}, run_pid="999999")
        out = self.tool("model_status", id="Skull1")
        self.assertEqual(out["status"], "interrupted")
        self.assertNotIn("answer", out)
        with self.assertRaises(ValueError):
            self.tool("model_status", id="Nope")


if __name__ == "__main__":
    unittest.main()
