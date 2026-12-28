import hashlib
import json
import unittest

from tests.core import ROOT, Server, api, archive, project

BASE = ROOT / "private/masso-20261220"

EXPECTED = {
    "hole.nc": 187,
    "cricket.nc": 1183,
    "Boomerang.nc": 1300,
    "sidor.nc": 1544,
    "top.nc": 1622,
    "top och sida.nc": 5812,
    "Lycksele.nc": 7266,
    "Hörlurar.nc": 15933,
    "egg.nc": 19642,
    "1001.nc": 20775,
    "Lightsaber.nc": 129416,
}
ROTARY = {"egg.nc": 56520, "1001.nc": 27000, "Lightsaber.nc": 209520}


class Archive(unittest.TestCase):
    @unittest.skipUnless(
        (BASE / "manifest.json").exists(), "private USB corpus not installed"
    )
    def test_originals(self):
        root = project()
        (root / "private").symlink_to(ROOT / "private")
        server = Server(root)
        catalog = server.api("/api/archive")
        self.assertEqual(sorted(EXPECTED), sorted(r["file"] for r in catalog))
        for index, row in enumerate(catalog):
            name = row["file"]
            with self.subTest(name=name):
                r = server.api(f"/api/archive/{index}")["report"]
                self.assertEqual(r["sha256"], row["sha256"])
                self.assertEqual(r["status"], "BLOCKED")
                self.assertTrue(r["errors"])
                self.assertTrue(r.get("insight"))
                self.assertEqual(len(r["moves"]), EXPECTED[name])
                self.assertEqual(r["rotary"], name in ROTARY)
                if r["rotary"]:
                    self.assertEqual(
                        max(abs(m["end"].get("A", 0)) for m in r["moves"]), ROTARY[name]
                    )
                    self.assertTrue(any(not m["end"] for m in r["moves"]))
                self.assertTrue(r.get("insight"))
                self.assertIsNone(r["insight"]["rapid_rate"])
                if name == "hole.nc":
                    pts = [m["end"] for m in r["moves"] if not m["rapid"]]
                    self.assertLess(pts[1]["Y"], 75)
                    self.assertEqual(min(p["X"] for p in pts), 25)
                    self.assertTrue(all(p["Z"] == 0 for p in pts))
                    self.assertTrue(any("S1" in e for e in r["errors"]))

    def test_unknown(self):
        for index in (-1, 100):
            with self.assertRaises(ValueError):
                api(f"/api/archive/{index}")


class Made(unittest.TestCase):
    """The archive of a server with programs made up here, so nothing private is needed."""

    def test_the_trace_stops_at_an_unknown_command(self):
        root, _ = archive(a="G21 G90 G0 X1 Y2 Z3\nG1 F100 X2\nG91 X1\nG0 X9\n")
        report = Server(root).api("/api/archive/0")["report"]
        self.assertEqual([m["line"] for m in report["moves"]], [1, 2])
        self.assertIn("trace stopped", "\n".join(report["errors"]))

    def test_a_program_that_changed_on_disk_is_refused(self):
        root, base = archive(a="G21 G90 G0 X1 Y2 Z3\nG1 F100 X2\n")
        (base / "a.nc").write_text("M30\n")
        with self.assertRaisesRegex(ValueError, "checksum"):
            Server(root).api("/api/archive/0")

    def test_a_kept_replay_is_used_only_whole_and_for_the_same_input(self):
        """A program over 1 MB is kept on disk. A changed byte in the copy, or another machine.json, is calculated again."""
        lines = "".join(f"G1 X{i % 90}.125 Y{i % 50}.250 Z-1.000 (row {i:06d})\n" for i in range(26000))
        root, _ = archive(a="G21 G90 G54\nG0 X0 Y0 Z5\nG1 F500\n" + lines + "M30\n")

        def ask():
            server = Server(root)  # a new process: the last answer is also remembered in memory
            try:
                return server.api("/api/archive/0")["report"]
            finally:
                server.stop()

        first = ask()
        kept = root / "out/replay-cache/trace"
        key, digest, payload = kept.read_bytes().split(b"\n", 2)
        self.assertEqual(hashlib.sha256(payload).hexdigest().encode(), digest)
        # a copy with a right checksum is what is shown: so it really is read
        mark = json.loads(payload)
        mark["report"]["errors"] = ["from the copy"]
        marked = json.dumps(mark).encode()
        write = lambda key, body: kept.write_bytes(key + b"\n" + hashlib.sha256(body).hexdigest().encode() + b"\n" + body)
        write(key, marked)
        self.assertEqual(ask()["errors"], ["from the copy"])
        kept.write_bytes(kept.read_bytes() + b" ")
        self.assertEqual(ask()["errors"], first["errors"])
        write(key, marked)
        (root / "machine.json").write_text(json.dumps({"controller": "other"}))
        self.assertNotIn("from the copy", ask()["errors"])


if __name__ == "__main__":
    unittest.main()
