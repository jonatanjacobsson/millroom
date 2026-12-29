import hashlib
import json
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

from tests.core import ROOT, SERVER, api, call_tool, environment, project, read, server
from tests.fake_controller import FakeController


def extents(stl):
    """Size of an STL in X, Y and Z."""
    points = [[float(n) for n in line.split()[1:]] for line in stl.splitlines() if line.strip().startswith("vertex")]
    return [max(p[a] for p in points) - min(p[a] for p in points) for a in range(3)]


class Mcp(unittest.TestCase):
    def rpc(self, proc, payload):
        proc.stdin.write(json.dumps(payload) + "\n")
        proc.stdin.flush()
        if "id" not in payload:
            return None
        line = proc.stdout.readline()
        self.assertTrue(line)
        return json.loads(line)

    @classmethod
    def setUpClass(cls):
        server().profile(read("machine.json"))  # another file may have left its own in the shared server

    def test_stdio_lists_tools(self):
        proc = subprocess.Popen(
            [str(SERVER), "mcp"],
            env=environment(server().root),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            init = self.rpc(
                proc,
                {
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "initialize",
                    "params": {"protocolVersion": "2024-11-05", "capabilities": {}},
                },
            )
            self.assertEqual(init["result"]["serverInfo"]["name"], "millroom")
            listed = self.rpc(
                proc, {"jsonrpc": "2.0", "id": 2, "method": "tools/list"}
            )
            names = [t["name"] for t in listed["result"]["tools"]]
            for name in (
                "generate_model",
                "submit_model",
                "draft_nc",
                "review_nc",
                "preview_live",
                "run_job",
                "run_model",
                "model_status",
                "read_tool",
                "save_tool",
                "lint_nc",
                "simulate_job",
                "screenshot_preview",
                "controller_connect",
                "controller_status",
                "controller_tools",
                "controller_upload",
                "controller_disconnect",
            ):
                self.assertIn(name, names)
        finally:
            proc.stdin.close()
            proc.stdout.close()
            proc.stderr.close()
            proc.kill()
            proc.wait(timeout=5)

    def test_an_upload_is_checked_and_only_stored(self):
        nc = (ROOT / "examples/four-axis/timing.nc").read_text()
        def send(arguments):
            return call_tool("controller_upload", arguments, env={"MILLROOM_URL": server().url})

        fake = FakeController(65535)
        fake.start()
        try:
            api("/api/controller/connect", {"host": "127.0.0.1"})
            with self.assertRaisesRegex(Exception, "Nothing was sent"):
                send({"name": "timing.nc", "source": nc, "sha256": "0" * 64})
            with self.assertRaisesRegex(Exception, "is running"):
                send({"name": "timing.nc", "source": nc})
            self.assertEqual(fake.uploads, [])
            fake.active = 0
            time.sleep(1)  # an answer of the controller is shared for 0.8 s
            digest = hashlib.sha256(nc.encode()).hexdigest()
            sent = send({"name": "timing.nc", "source": nc, "sha256": digest})
            self.assertEqual((sent["uploaded"]["name"], sent["uploaded"]["bytes"]), ("timing.nc", len(nc)))
            self.assertEqual((sent["loaded"], sent["sha256"], sent["mill_review"]["sha256"]), (False, digest, digest))
            self.assertEqual(len(fake.uploads), 1)
        finally:
            api("/api/controller/disconnect", {})
            fake.close()

    def test_generate_draft_review_round_trip(self):
        model = call_tool("generate_model", {"synthetic": True, "stock": [0, 0, -12, 80, 55, 0]})
        self.assertTrue(model["synthetic"])
        self.assertIn("Synthetic", model["label"])
        self.assertEqual(extents((server().root / model["path"]).read_text()), [80.0, 55.0, 12.0])
        drafted = call_tool("draft_nc", {"synthetic": True})
        self.assertTrue(drafted["drafted"])
        self.assertEqual(drafted["report"]["status"], "BLOCKED")
        self.assertTrue(drafted["mill_review"]["sha256"])
        self.assertIn("G21 G90 G17 G54", drafted["source"])
        review = server().root / drafted["mill_review"]["out"] / "review.json"
        self.assertTrue(review.exists())
        submitted = call_tool("submit_model", {"path": model["path"]})
        self.assertEqual(submitted["model"]["triangles"], 12)
        self.assertIn("documented CAM operation", submitted["missing"])

    def test_missing_setup_stays_explicit(self):
        result = call_tool("run_job", {"brief": "Plan a groove in a plate.", "preview": False})
        self.assertEqual(result["status"], "NEEDS INPUT")
        self.assertTrue(result["missing"])
        profile = call_tool("profile", {})
        self.assertIsNone(profile["profile"]["g54_tool_center_bounds_mm"])
        self.assertIn("installed_tool", profile["missing"])

    def run_job(self, **args):
        return call_tool("run_job", dict(args, preview=False))

    def example_setup(self):
        return json.loads((ROOT / "examples/setup.json").read_text())

    def test_complete_job_is_not_asked_for_again(self):
        result = self.run_job(brief="Here is my finished job", job=self.example_setup())
        self.assertTrue(result["drafted"], result.get("missing"))
        self.assertEqual(result["status"], "BLOCKED")

    def sign(self, clamp):
        cut = {"clearance": 15, "rpm": 18000, "feed": 1500, "plunge": 400, "stepdown": 2}
        return call_tool("run_job", {"preview": False, "brief": "Small sign in pine", "job": {
            "brief": "Small sign in pine", "material": "pine", "stock": [0, 0, -18, 200, 120, 0], "fixtures": [clamp],
            "tool": {"name": "6 mm flat", "diameter": 6, "flute": 22, "stickout": 30, "holder": 32, "rpm_limit": 24000, "center_cut": True},
            "operations": [
                {"kind": "pocket", "x": 20, "y": 20, "width": 160, "height": 80, "depth": 8, "stepover": 2.4, **cut},
                {"kind": "drill", "points": [[12, 12], [188, 12], [188, 108], [12, 108]], "depth": 10, **cut},
            ]}})

    def test_a_clamp_under_the_holder_gives_a_checked_choice(self):
        out = self.sign([80, -15, 0, 120, 15, 25])
        self.assertEqual((out["intake"]["status"], out["intake"]["missing"]), ("JOB SUPPLIED", []))
        loop = out["validation_loop"]
        self.assertIn("35 mm stickout instead of 30 mm", loop["choices"][0])
        self.assertEqual(out["job"]["tool"]["stickout"], 30)  # offered, never changed
        self.assertIn("raised from 15 to 30", loop["changed"])

    def test_a_clamp_in_the_cut_has_to_be_moved_and_no_rapid_goes_through_it(self):
        loop = self.sign([80, 10, 0, 120, 40, 25])["validation_loop"]
        self.assertIn("raised from 15 to 30", loop["changed"])
        self.assertNotIn("choices", loop)
        for row in loop["findings"]:
            self.assertIn("until the user moves the fixture", row["advice"])
            self.assertNotIn("rapids", row)

    def test_a_long_document_says_that_it_goes_on(self):
        first = call_tool("read_doc", {"path": "docs/workshop.md"})
        self.assertIn("Read on with from 20000", first["cut_off"])
        text, at = first["text"][:20000], 20000
        while "cut_off" in (part := call_tool("read_doc", {"path": "docs/workshop.md", "from": at})):
            text, at = text + part["text"][:20000], at + 20000
        self.assertEqual(text + part["text"], (ROOT / "docs/workshop.md").read_text())

    def test_brief_geometry_is_merged_into_the_supplied_setup(self):
        example = self.example_setup()
        setup = {
            "material": "aluminium",
            "stock": [0, 0, -10, 100, 70, 0],
            "fixtures": [],
            "tool": example["tool"],
        }
        result = self.run_job(brief="centered 40x30 pocket 4 mm deep", job=setup)
        self.assertTrue(result["drafted"], result.get("missing"))
        shape = result["job"]["shape"]
        self.assertEqual((shape["x"], shape["y"], shape["width"], shape["depth"]), (30, 20, 40, 4))
        self.assertEqual(result["job"]["material"], "aluminium")
        clash = self.run_job(
            brief="100x70x10 plate with a centered 40x30 pocket 4 mm deep",
            job=dict(setup, stock=[0, 0, -12, 100, 70, 0]),
        )
        self.assertEqual(clash["status"], "NEEDS INPUT")
        self.assertIn("stock differs between the brief and the job", clash["missing"])

    def test_the_highest_speed_of_a_cutter_is_not_the_speed_to_run(self):
        for brief in ("max 24000 rpm, run 18000 rpm", "18000 rpm, cutter up to 24000 rpm", "24000 rpm max; use 18000 rpm"):
            out = self.run_job(brief="100x70x10 mm pine plate, centered 40x30 pocket 4 mm deep, " + brief)
            self.assertIn('"value": 18000', json.dumps(out), brief)
            self.assertNotIn('"value": 24000', json.dumps(out), brief)

    def test_sizes_outside_the_shape_are_pointed_out(self):
        out = self.run_job(brief="Letters in pine", job={"text": "OAK", "height": 40, "depth": 3})
        self.assertEqual(out["job_fields_not_used"]["fields"], ["text", "height", "depth"])

    def test_multi_operation_job_posts_one_reviewed_program(self):
        result = self.run_job(
            brief="two 120x80 brackets nested on 300x120x9, 0.5 mm breakthrough, 4 mm cutter",
            synthetic=True,
        )
        self.assertTrue(result["drafted"], result.get("missing"))
        self.assertEqual([op["kind"] for op in result["job"]["operations"]], ["profile"] * 2)
        self.assertEqual(result["status"], "BLOCKED")
        self.assertTrue(result["mill_review"]["sha256"])

    def test_synthetic_flag_does_not_swap_in_the_demo_part(self):
        result = self.run_job(brief="32 mm round pocket in 80x80x12", synthetic=True)
        self.assertFalse(result["drafted"])
        self.assertEqual(result["status"], "NEEDS INPUT")

    def test_live_publish_keeps_job(self):
        job = json.loads((ROOT / "examples/setup.json").read_text())
        before = api("/api/live")["seq"]
        published = api(
            "/api/live",
            {
                "job": job,
                "source": "G21\n",
                "status": "BLOCKED",
                "origin": "test",
            },
        )
        self.assertEqual(published["seq"], before + 1)
        self.assertEqual(api("/api/live")["job"]["brief"], job["brief"])
        self.assertEqual(api("/api/live")["status"], "BLOCKED")

    def test_review_requires_job_unless_synthetic(self):
        with self.assertRaisesRegex(ValueError, "Job setup required"):
            call_tool("review_nc", {"source": "G21 G90 G17 G54\nM30\n"})

    def test_save_and_read_tool_requires_number_and_revision(self):
        tool = {
            "name": "MCP test 6 mm flat",
            "number": "MCP-T1",
            "revision": "A",
            "diameter": 6,
            "flute": 12,
            "stickout": 22,
            "holder": 32,
            "rpm_limit": 12000,
            "center_cut": True,
        }
        root = project()
        saved = call_tool("save_tool", root=root, arguments={"tool": tool})
        self.assertEqual(saved["tool"]["number"], "MCP-T1")
        read = call_tool("read_tool", root=root, arguments={"number": "MCP-T1"})
        self.assertEqual(read["tool"]["revision"], "A")
        with self.assertRaisesRegex(ValueError, "distinct"):
            call_tool("save_tool", root=root, arguments={"tool": tool})
        # the revision of a place in the machine counts up by itself
        again = call_tool("save_tool", root=root, arguments={"tool": {**tool, "revision": "", "number": "MCP-T2"}})
        self.assertEqual(again["tool"]["revision"], "1")
        again = call_tool("save_tool", root=root, arguments={"tool": {**tool, "revision": "", "number": "MCP-T2"}})
        self.assertEqual(again["tool"]["revision"], "2")

    def test_a_cutter_from_the_library_or_from_iso_codes(self):
        root = project()
        common = call_tool("save_tool", root=root, arguments={"cutter": "v60-12.7", "name": "My V", "tool": {"LPR": 30}})
        self.assertEqual(common["tool"]["stickout"], 30)
        self.assertEqual([u["key"] for u in common["unknown"]][:2], ["holder", "rpm_limit"])
        self.assertIn(("SIG", 60), [(s["code"], s["value"]) for s in common["sizes"]])
        coded = call_tool("save_tool", root=root, arguments={"name": "Bull", "tool": {"shape": "bull", "DC": 6, "APMX": 22, "RE": 1, "DCONMS": 6}})
        self.assertEqual(coded["tool"]["corner_radius"], 1)
        self.assertNotIn("DC", coded["tool"])
        with self.assertRaisesRegex(ValueError, "corner_radius"):
            call_tool("save_tool", root=root, arguments={"name": "Bull", "tool": {"shape": "bull", "DC": 6, "APMX": 22}})
        with self.assertRaisesRegex(ValueError, "list_cutters"):
            call_tool("save_tool", root=root, arguments={"cutter": "nothing"})
        self.assertEqual(call_tool("list_tools", root=root)["count"], 2)

    def test_lint_and_simulate_synthetic_job(self):
        drafted = call_tool("draft_nc", {"synthetic": True})
        linted = call_tool(
            "lint_nc",
            {"source": drafted["source"], "synthetic": True},
        )
        self.assertTrue(linted["linted"])
        self.assertEqual(linted["sha256"], drafted["mill_review"]["sha256"])
        simulated = call_tool("simulate_job", {"synthetic": True})
        self.assertTrue(simulated["simulated"])
        self.assertIn(simulated["stock"]["kernel"], ("millroom-rust",))
        self.assertGreater(simulated["stock"]["removedVolume"], 0)
        self.assertEqual(simulated["status"], "BLOCKED")
        self.assertFalse(simulated["stock"]["kernels"]["manifold_authority"])

    def test_submit_rejects_private_path(self):
        with tempfile.TemporaryDirectory() as folder:
            outsider = Path(folder) / "part.stl"
            outsider.write_text("solid x\nendsolid x\n")
            with self.assertRaisesRegex(ValueError, "inside the Millroom project"):
                call_tool("submit_model", {"path": str(outsider)})


if __name__ == "__main__":
    unittest.main()
