"""The Lua generator: the same motion as the ordinary draft, and refused when the two do not agree."""
import unittest

from tests.core import NEEDS_LUA, Server, analyze, folder, program_from, read, review


@NEEDS_LUA
class LuaJob(unittest.TestCase):
    def setUp(self):
        self.j = read("examples/setup.json")
        self.j["generator"] = "lua"
        self.j["vacuum"] = False

    def test_examples(self):
        for changes in [
            {},
            {"depth": 1.23, "stepdown": 0.4, "x": -12.5},
            {"depth": 0.3, "stepdown": 0.1},
            {"depth": 0.1, "stepdown": 1},
        ]:
            r = self.j["rectangle"] | changes
            lua, plain = program_from({**self.j, "rectangle": r}), program_from({**self.j, "rectangle": r, "generator": None})
            self.assertNotEqual(lua, plain)
            a, b = review(lua), review(plain)
            for key in ("moves", "errors", "status", "trace"):
                self.assertEqual(a[key], b[key], key)

    def test_blockers(self):
        self.j["fixtures"] = [[25, 5, 0, 30, 18, 12]]
        result = analyze(self.j, {})
        self.assertIn("G0 Z5.0000", result["source"])
        self.assertEqual(result["report"]["status"], "BLOCKED")
        self.assertIn("L7 Cutter", " ".join(result["report"]["errors"]))

    def test_bad_step(self):
        with self.assertRaises(ValueError):
            program_from({**self.j, "rectangle": self.j["rectangle"] | {"stepdown": 0}})

    def test_disagreement(self):
        tools = folder()
        (tools / "lua5.4").write_text("#!/bin/sh\ncat > /dev/null\necho M30\n")
        (tools / "lua5.4").chmod(0o755)
        server = Server(env={"PATH": f"{tools}:/usr/bin:/bin"})
        self.addCleanup(server.stop)
        with self.assertRaisesRegex(ValueError, "disagree"):
            server.api("/api/review", self.j)


if __name__ == "__main__":
    unittest.main()
