import gzip
import hashlib
import json
import unittest
from tests.core import ROOT, Server, project


# parts made here by the model loop also appear in out/bench; they are not part of the published set
PUBLIC = {"Lightsaber", "1001", "egg", "impeller", "wave", "coldplate", "diffuser", "mould", "cycloid"}


@unittest.skipUnless((ROOT/"out/bench/impeller.json").exists(), "large local benchmark pack missing")
class PartBench(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        root = project()
        (root / "out/bench").symlink_to(ROOT / "out/bench")
        cls.server = Server(root)

    def test_exact_files_and_layers(self):
        rows = self.server.api("/api/bench")
        self.assertEqual(len([r for r in rows if not r.get("chess") and r["id"] in PUBLIC]), 9)
        for row in rows:
            name = row["id"]
            if not row.get("chess") and name not in PUBLIC:
                continue
            with self.subTest(name=name):
                root = ROOT/"out/bench"
                with gzip.open(root/(name+".nc.gz")) as nc:
                    raw = nc.read()
                self.assertEqual(len(raw),row["bytes"])
                self.assertEqual(hashlib.sha256(raw).hexdigest(),row["sha256"])
                self.assertEqual(raw.count(b"\n"),row["lines"])
                self.assertEqual(row["status"],"BLOCKED")
                self.assertTrue(row["trace"]["complete"])
                with gzip.open(root/(name+".mesh.gz")) as packed:
                    mesh = packed.read()
                if row.get("chess"):
                    self.assertEqual(raw.count(b" M6\n"),2)
                    self.assertEqual(len(mesh),row["shape"][0]*row["shape"][1]*6)
                    self.assertLess(row["stages"][-1]["rms"],.15)
                    self.assertLess(row["stages"][-1]["gouge"],.002)
                    with gzip.open(root/(name+".stl.gz")) as stl:
                        self.assertEqual(int.from_bytes(stl.read(84)[80:],"little"),row["faces"])
                elif row["rotary"]:
                    frames = json.loads(mesh)["frames"]
                    self.assertGreater(len(frames),30)
                    self.assertLessEqual(frames[-1]["t"],row["segments"])
                else:
                    self.assertEqual(raw.count(b" M6\n"),4)
                    self.assertGreater(row["lines"],500000)
                    h,w = row["shape"]
                    self.assertEqual(len(mesh),h*w*2*5)
                    errors = [s["rms"] for s in row["stages"]]
                    self.assertEqual(errors, sorted(errors,reverse=True))
                    self.assertLess(errors[-1],.2)

    @unittest.skipUnless((ROOT/"out/bench/chessboard.json").exists(), "no chess pack")
    def test_chess_set(self):
        rows = {r["id"]:r for r in self.server.api("/api/bench") if r.get("chess")}
        self.assertEqual({k:r["quantity"] for k,r in rows.items()},
                         dict(chessboard=1,pawn=16,king=2,queen=2,bishop=4,rook=4,knight=4))
        for name,r in rows.items():
            board=name=="chessboard"
            self.assertEqual([t["sku"] for t in r["tools"]],["191.060.11","191.635.11" if board else "152.060.162"])
            if not board:
                self.assertIn("A",r["trace"]["last_position_mm"])
                self.assertEqual(r["trace"]["last_position_mm"]["Z"],22)
            self.assertTrue(r["stages"][1]["rms"]<r["stages"][0]["rms"])
