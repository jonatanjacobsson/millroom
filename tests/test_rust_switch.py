"""The program when something is wrong with it or it is asked a lot at once: an error in words, never a clean answer."""
import concurrent.futures
import subprocess
import unittest

from tests.core import SERVER, Server, analyze, environment, folder, project, read, server, standin, validated
from tests.parts import PROFILE, TOOL, plate

STATUSES = {"BLOCKED", "MANUAL REVIEW"}
CLEAN = "G21 G90 G17\nG0 Z5\nG0 X0 Y0\nM3 S10000\nG1 Z-1 F200\nG1 X20 F600\nG0 Z5\nM5\nM30\n"
PROGRAMS = {
    "clean": CLEAN,
    "comment only": "(nothing here)\n",
    "unknown words": "G21 G90\nG1 X10 F100\nQ9 W3\nM30\n",
    "outside travel": "G21 G90 G17\nG0 Z5\nG1 X9999 Y9999 Z-500 F100000\nM30\n",
    "no units": "G90\nG0 X1\n",
}


class Engine(unittest.TestCase):
    def test_another_engine_is_refused_at_the_start(self):
        root = project()
        for value in ("python", "rusty", "Rust", "auto", "0", " rust"):
            with self.subTest(value):
                done = subprocess.run([SERVER, "serve", "--port", "0"], env=environment(root, MILLROOM_ENGINE=value), cwd=root,
                                      capture_output=True, text=True, timeout=20)
                self.assertNotEqual(done.returncode, 0)
                self.assertIn("MILLROOM_ENGINE", done.stderr)


class BrokenCore(unittest.TestCase):
    """The collision check is a program of its own. When it fails nothing is said to be free of collisions."""

    def broken(self):
        where = folder()

        def script(name, body, mode=0o755):
            path = where / name
            path.write_text('#!/bin/sh\n[ "$1" = version ] && exec echo stand-in\n' + body)
            path.chmod(mode)
            return path

        return {
            "missing": where / "does-not-exist",
            "not executable": script("plain", "echo '{}'\n", 0o644),
            "garbage": script("garbage", "cat >/dev/null; echo 'this is not json'\n"),
            "empty output": script("empty", "cat >/dev/null\n"),
            "truncated json": script("trunc", "cat >/dev/null; printf '{\"result\": \"NO COLL'\n"),
            "exit 3 no output": script("exit3", "cat >/dev/null; echo boom >&2; exit 3\n"),
            "error key": script("errkey", "cat >/dev/null; echo '{\"error\":\"nope\"}'\n"),
            "json null": script("null", "cat >/dev/null; echo null\n"),
            "json list": script("list", "cat >/dev/null; echo '[]'\n"),
            "killed": script("killed", "cat >/dev/null; kill -9 $$\n"),
        }

    def test_each_failure_is_an_error_in_words(self):
        for name, core in self.broken().items():
            with self.subTest(name):
                where = Server(env={"MILLROOM_CORE": core})
                try:
                    got = validated(CLEAN, plate(tool={**TOOL, "shank": 6}), where)
                    self.assertEqual(got["state"], "error", got)
                    self.assertTrue(got["error"])
                    self.assertNotIn("result", {k for k, v in got.items() if v})
                except ValueError as exc:
                    self.assertTrue(str(exc))
                finally:
                    where.stop()

    def test_a_good_stand_in_passes(self):
        """The test above can tell: a program that answers rightly is used as it is."""
        where = Server(env={"MILLROOM_CORE": standin({"result": "FINDINGS", "groups": [], "not_checked": []})})
        self.addCleanup(where.stop)
        got = validated(CLEAN, plate(tool={**TOOL, "shank": 6}), where)
        self.assertEqual((got["state"], got["result"]["result"]), ("done", "FINDINGS"))


class Http(unittest.TestCase):
    def test_eight_concurrent_stock_requests_agree(self):
        request = analyze(plate(), PROFILE)
        request = {"job": request["job"], "source": request["source"]}
        with concurrent.futures.ThreadPoolExecutor(8) as pool:
            replies = list(pool.map(lambda _: server().ask("/api/stock", request), range(8)))
        self.assertEqual([status for status, _ in replies], [200] * 8)
        self.assertEqual(replies[0][1]["kernel"], "millroom-rust")
        for _, other in replies[1:]:
            self.assertEqual(other, replies[0][1])


class Status(unittest.TestCase):
    """Review never says anything but BLOCKED or MANUAL REVIEW."""

    def test_programs(self):
        job = {k: v for k, v in plate().items() if k != "operations"}
        for name, source in PROGRAMS.items():
            for cfg in (read("machine.json"), PROFILE):
                with self.subTest(name):
                    self.assertIn(analyze({**job, "source": source}, cfg)["report"]["status"], STATUSES)

    def test_job_review(self):
        for extra in ({}, {"breakthrough_allowance_mm": 0}):
            for cfg in (read("machine.json"), PROFILE):
                with self.subTest(extra):
                    self.assertIn(analyze(plate(**extra), cfg)["report"]["status"], STATUSES)


if __name__ == "__main__":
    unittest.main()
