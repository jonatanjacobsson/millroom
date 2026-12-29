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

    def tool(self, name, /, **arguments):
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

    def model(self, name, size):
        """A plain block as ASCII STL."""
        p = [(x, y, z) for x in (0, size[0]) for y in (0, size[1]) for z in (0, size[2])]
        sides = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
        faces = [[p[i] for i in t] for a, b, c, d in sides for t in ((a, b, c), (a, c, d))]
        rows = "".join("facet normal 0 0 0\nouter loop\n" + "".join("vertex %g %g %g\n" % v for v in f) + "endloop\nendfacet\n" for f in faces)
        (self.root / "models").mkdir(exist_ok=True)
        (self.root / "models" / name).write_text(f"solid block\n{rows}endsolid block\n")
        return f"models/{name}"

    def test_a_model_alone_is_planned_and_started_and_says_what_it_assumed(self):
        path = self.model("small block.stl", (40, 30, 10))
        out = self.tool("run_model", model_path=path, rounds=1)
        self.assertEqual((out["started"], out["id"], out["mode"]), (True, "smallblock", "planar"), out)
        self.assertIn("stock", [q["id"] for q in out["assumed"]])
        self.assertFalse(out["authorizes_machining"])
        self.assertEqual(out["setup"], "S1")
        until = time.monotonic() + 100
        while (now := self.tool("model_status", id=out["id"]))["status"] == "running" and time.monotonic() < until:
            time.sleep(0.3)
        self.assertEqual((now["status"], now["round_count"]), ("finished", 1), now)
        again = self.tool("run_model", model_path=path, name="own", stock=[0, 0, -12, 60, 50, 0], rounds=1)
        # thicker wood than the part needs two set-ups, and they run one at a time
        self.assertEqual((again["id"], again["setups"], again["stock"]), ("ownS1", ["S1", "S2"], [0, 0, -12, 60, 50, 0]))
        self.assertNotIn("stock", [q["id"] for q in again["assumed"]])
        self.tool("model_status", id="ownS1", stop=True)

    def test_a_model_that_does_not_fit_is_asked_about_and_not_started(self):
        out = self.tool("run_model", model_path=self.model("big.stl", (3000, 2000, 10)), units="mm")
        self.assertEqual((out["started"], out["status"], out["questions"][0]["id"]), (False, "NEEDS DECISION", "too_large"))
        self.assertIn("1220", out["reason"])
        self.assertFalse(list(self.loops.iterdir()))

    def test_only_models_inside_the_project_and_sound_arguments(self):
        path = self.model("a.stl", (40, 30, 10))
        for wrong in ({"model_path": "../a.stl"}, {"model_path": "models/none.stl"}, {"model_path": "machine.json"},
                      {"model_path": path, "stock": [1, 2, 3]}, {"model_path": path, "units": "foot"}, {"model_path": path, "answers": 5},
                      {"model_path": path, "setup": "S9"}):
            with self.assertRaises(ValueError, msg=str(wrong)):
                self.tool("run_model", **wrong)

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
