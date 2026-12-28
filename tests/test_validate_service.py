"""The backend validation service, against a stand-in core that follows research/validate/CONTRACT.md."""
import json
import os
import stat
import sys
import time
import unittest

from tests.core import Server, folder

FAKE = '''#!{py}
import json, sys, time
if sys.argv[1] == "version":
    print("fake-core 1"); sys.exit(0)
req = json.loads(sys.stdin.read() or "{{}}")
nc = req.get("nc", "")
if "FAIL" in nc:
    print(json.dumps({{"error": "bad geometry"}})); sys.exit(2)
if "GARBAGE" in nc:
    print("not json"); sys.exit(0)
total = 100
for i in range(0, total + 1, 20):
    sys.stderr.write(f"progress {{i * 10}} {{total * 10}} walk\\n"); sys.stderr.flush()
    if "SLOW" in nc: time.sleep(0.4)
group = {{"id": "g1", "kind": "rapid_in_stock", "part": "flutes", "target": "stock", "severity": "collision",
         "count": 3, "lines": [[4, 6]], "tool": 1, "worst": {{"line": 5, "nc": "G0 X1", "point": [1, 2, 3, 0], "depth_mm": 2.0}},
         "first": {{"line": 4, "nc": "G0 X0", "point": [0, 2, 3, 0]}},
         "fix": {{"action": "retract_before_rapid", "value": None, "unit": "mm", "needs_user": False, "text": "Retract first"}}}}
print(json.dumps({{"result": "FINDINGS" if "HIT" in nc else "CLEAN", "groups": [group] if "HIT" in nc else [],
                  "checked": [], "not_checked": [], "error_mm": {{}}, "stats": {{"moves": 5}}, "authorizes_machining": True}}))
'''


class Service(unittest.TestCase):
    def setUp(self):
        core = folder() / "core"
        core.write_text(FAKE.format(py=sys.executable))
        core.chmod(core.stat().st_mode | stat.S_IXUSR)
        self.env = {"MILLROOM_CORE": core, "MILLROOM_VALIDATE_DIR": folder()}
        self.server = self.serve()

    def serve(self, root=None, **env):
        server = Server(root, env={**self.env, **env})
        self.addCleanup(server.stop)
        return server

    def start(self, nc, job=None):
        return self.server.api("/api/validate", {"nc": nc, "job": job or {}})["id"]

    def status(self, id_):
        return self.server.api("/api/validate/" + id_)

    def wait(self, id_, states=("queued", "running"), seconds=20, seen=None):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            got = self.status(id_)
            if got["state"] not in states:
                return got
            if seen is not None:
                seen.append(got["progress"])
            time.sleep(0.03)
        self.fail(f"still {got['state']}")

    def running(self, nc):
        id_ = self.start(nc)
        self.assertEqual(self.wait(id_, ("queued",))["state"], "running")
        pid = json.loads((self.env["MILLROOM_VALIDATE_DIR"] / id_ / "state.json").read_text())["pid"]
        os.kill(pid, 0)
        return id_, pid

    def assert_gone(self, pid):
        with self.assertRaises(OSError):
            for _ in range(80):
                os.kill(pid, 0)
                time.sleep(0.05)

    def test_clean_and_findings_results_never_authorize(self):
        clean = self.wait(self.start("G1 X1\n"))["result"]
        self.assertEqual(clean["result"], "CLEAN")
        self.assertIs(clean["authorizes_machining"], False)
        hit = self.wait(self.start("HIT\n"))["result"]
        self.assertEqual((hit["result"], hit["groups"][0]["lines"]), ("FINDINGS", [[4, 6]]))
        self.assertIs(hit["authorizes_machining"], False)

    def test_progress_is_reported_while_running(self):
        seen = []
        self.wait(self.start("SLOW\n"), seen=seen)
        self.assertTrue(any(0 < p["done"] < p["total"] for p in seen), seen)
        self.assertEqual(seen[-1]["phase"], "walk")

    def test_same_input_is_cached_and_changed_input_is_not(self):
        job = {"stock": [0, 0, -5, 10, 10, 0]}
        a = self.start("SLOW X1\n", job)
        self.wait(a)
        again = self.server.api("/api/validate", {"nc": "SLOW X1\n", "job": job})
        self.assertEqual((again["id"], again["state"]), (a, "done"))  # at once, though this core takes 2 s
        self.assertNotEqual(self.start("SLOW X2\n", job), a)
        self.assertNotEqual(self.start("SLOW X1\n", {"stock": [0, 0, -5, 10, 11, 0]}), a)

    def test_cancel_stops_the_process_and_is_never_clean(self):
        id_, pid = self.running("SLOW SLOW\n")
        self.server.api(f"/api/validate/{id_}/cancel", {})
        out = self.wait(id_)
        self.assertEqual(out["state"], "cancelled")
        self.assertNotIn("result", out)
        self.assert_gone(pid)

    def test_time_limit_stops_the_check(self):
        self.server = self.serve(MILLROOM_VALIDATE_LIMIT_S=0.3)
        out = self.wait(self.start("SLOW limit\n"))
        self.assertEqual(out["state"], "timeout")
        self.assertIn("not fully checked", out["error"])
        self.assertNotIn("result", out)

    def test_error_in_the_core_is_an_error_not_clean(self):
        out = self.wait(self.start("FAIL\n"))
        self.assertEqual(out["state"], "error")
        self.assertIn("bad geometry", out["error"])
        self.assertNotIn("result", out)
        out = self.wait(self.start("GARBAGE\n"))
        self.assertEqual(out["state"], "error")
        self.assertNotIn("result", out)

    def test_interrupted_check_after_restart(self):
        id_, pid = self.running("SLOW restart\n")
        self.server.process.kill()  # no orderly end: the state file still says running
        self.server.process.wait()
        self.server = self.serve(self.server.root)
        out = self.status(id_)
        self.assertEqual(out["state"], "interrupted")
        self.assertNotIn("result", out)
        self.assertIn("not fully checked", out["error"])
        self.assert_gone(pid)
        self.assertEqual(self.wait(self.start("SLOW restart\n"))["state"], "done")

    def test_two_requests_at_once_run_one_after_the_other(self):
        first, _ = self.running("SLOW one\n")
        second = self.start("SLOW two\n")
        self.assertNotEqual(first, second)
        self.assertEqual((self.status(first)["state"], self.status(second)["state"]), ("running", "queued"))
        self.assertEqual(self.status(second)["ahead"], 0)
        self.assertEqual([self.wait(i)["state"] for i in (first, second)], ["done", "done"])

    def test_routes(self):
        id_ = self.start("G1 X1\n")
        self.assertEqual(self.wait(id_)["state"], "done")
        for path, data in (("/api/validate/../../etc", None), ("/api/validate/" + "0" * 64, None), ("/api/validate", {"nc": ""}), ("/api/validate", {})):
            with self.subTest(path), self.assertRaises(ValueError):
                self.server.api(path, data)

    def test_a_core_without_the_command_is_an_error_not_clean(self):
        self.env["MILLROOM_CORE"].write_text('#!/bin/sh\necho \'{"error":"usage: millroom-core review|stock|rotary|version"}\'\n')
        out = self.wait(self.start("G1 X1\n"))
        self.assertEqual(out["state"], "error")
        self.assertNotIn("result", out)


if __name__ == "__main__":
    unittest.main()
