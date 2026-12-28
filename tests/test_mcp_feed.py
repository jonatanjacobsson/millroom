"""Which AI clients the page shows as connected, and what they did.

That a client without a report for 15 s is not connected is tested in rust/crates/server/src/mcp_feed.rs.
"""
import json
import subprocess
import tempfile
import time
import unittest

from tests.core import SERVER, Server, environment, read


def wait_for(check, seconds=8):
    end = time.time() + seconds
    while time.time() < end:
        if check():
            return True
        time.sleep(0.05)
    return False


class Feed(unittest.TestCase):
    def setUp(self):
        self.server = Server()
        self.addCleanup(self.server.stop)

    def feed(self, data=None):
        return self.server.api("/api/mcp", data)

    def test_connected_until_it_says_goodbye(self):
        self.feed({"event": "hello", "session": "a", "client": "claude-code"})
        self.assertEqual(self.feed()["connected"], 1)
        self.feed({"event": "bye", "session": "a", "client": "claude-code"})
        self.assertEqual(self.feed()["connected"], 0)

    def test_reports_are_bounded(self):
        for i in range(100):
            self.feed({"event": "call", "session": str(i), "client": "x" * 999, "tool": "status", "title": "t" * 9999})
        state = self.feed()
        self.assertEqual(len(state["sessions"]), 20)
        self.assertEqual(len(state["activity"]), 60)
        self.assertLess(len(json.dumps(state)), 60000)
        for bad in ([], {}, {"event": "start", "session": "a"}, {"event": "hello"}):
            with self.assertRaises(ValueError):
                self.feed(bad)

    def test_live_status_cannot_claim_approval(self):
        self.assertEqual(self.server.api("/api/live", {"job": read("examples/setup.json"), "status": "APPROVED"})["status"], "BLOCKED")

    def test_stdio_client_reaches_the_page_it_is_pointed_at(self):
        with tempfile.TemporaryDirectory() as elsewhere:
            proc = subprocess.Popen(
                [str(SERVER), "mcp"],
                cwd=elsewhere,
                env=environment(self.server.root, MILLROOM_URL=self.server.url),
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                text=True,
            )

            def rpc(i, method, params):
                proc.stdin.write(json.dumps({"jsonrpc": "2.0", "id": i, "method": method, "params": params}) + "\n")
                proc.stdin.flush()
                return json.loads(proc.stdout.readline())["result"]

            def call(i, name, **arguments):
                reply = rpc(i, "tools/call", {"name": name, "arguments": arguments})
                self.assertNotIn("structuredContent", reply)
                return reply, json.loads(reply["content"][0]["text"])

            try:
                rpc(1, "initialize", {"clientInfo": {"name": "test-client", "version": "7"}})
                self.assertTrue(wait_for(lambda: self.feed()["connected"] == 1))
                reply, ran = call(2, "run_job", brief="make an example toolbox 300x150x100")
                self.assertLess(len(json.dumps(reply)), 60000)
                self.assertTrue(ran["live"]["previewed"], ran["live"])
                self.assertNotIn("trace", ran["report"])
                live = self.server.api("/api/live")
                self.assertEqual(live["mill_review"]["sha256"], ran["mill_review"]["sha256"])
                self.assertEqual(live["status"], ran["status"])

                job = read("examples/setup.json")
                reply, shown = call(3, "preview_live", job=job, status="MANUAL REVIEW", report={"errors": []})
                self.assertEqual(shown["status"], "BLOCKED")
                reply, wrong = call(4, "preview_live", job=job, source="G21\nM30\n")
                self.assertTrue(reply["isError"])
                self.assertIn("does not match", wrong["error"])

                self.assertTrue(wait_for(lambda: len(self.feed()["activity"]) == 3))
                state = self.feed()
                self.assertEqual([a["ok"] for a in state["activity"]], [False, True, True])
                self.assertEqual(state["sessions"][0]["client"], "test-client")
                self.assertEqual(state["job"]["sha256"], shown["mill_review"]["sha256"])
            finally:
                proc.stdin.close()
                proc.wait(timeout=8)
                proc.stdout.close()
            self.assertTrue(wait_for(lambda: self.feed()["connected"] == 0))


if __name__ == "__main__":
    unittest.main()
