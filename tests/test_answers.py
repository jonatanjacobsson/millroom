"""The whole program against its recorded answers: every route, tool and command, with made-up jobs only.

The recordings in tests/golden hold what the Rust program answered on 2026-12-23, when each of these steps had
been compared with the Python backend it replaced. After a wanted change of an answer, look at what differs and
record again:

    MILLROOM_RECORD=1 python -m unittest tests.test_answers

The project files that the answers are made from are in the recording too, so a later change of an example does
not break a test. Private files are never copied in.
"""
import gzip
import hashlib
import json
import math
import os
import re
import shutil
import socket
import subprocess
import sys
import unittest

from tests.core import ROOT, SERVER, folder

GOLDEN = ROOT / "tests/golden"
RECORD = bool(os.environ.get("MILLROOM_RECORD"))
ALONE = ["unshare", "-Unm", "--map-current-user", "--keep-caps", "--"]
INPUTS = re.compile(r"machine\.json|examples/[^/]*\.(json|lua)|examples/render/.*|lua/.*|docs/(gcodes|axis-limits|machine-measured)\.json|docs/workshop\.md"
                    r"|research/onefinity/(guide\.md|sources\.json)|research/masso/controller-link\.md|web/setup-geometry\.json")

# Values that differ between two runs of the same program.
VOLATILE = [
    (re.compile(r"\b(out/export/)\d{8}[-T]\d{6}[\w-]*"), r"\1<stamp>"),
    (re.compile(r"\d{8}T\d{6}\d*Z?(-\d+)*|\d{8}-\d{6}(-\d+)*"), "<stamp>"),
    (re.compile(r"\brun-[a-z0-9_]{8}\b"), "run-<random>"),
    (re.compile(r"\bpart-[a-z0-9_]{8}\b"), "part-<random>"),
    (re.compile(r"/\S*/millroom(-core)?\b"), "<program>"),
    (re.compile(r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d(:\d\d)?(\.\d+)?(\+\d\d:\d\d|Z)?"), "<time>"),
    (re.compile(r"(-|\b)[0-9a-f]{8}\b(?=/|$)"), "<id>"),
    (re.compile(r"\bShown \d+ s ago\b"), "Shown <n> s ago"),
]
VERSION = re.search(r'^version = "(.+)"', (ROOT / "rust/Cargo.toml").read_text(), re.M)[1]
VOLATILE_KEYS = {"seconds", "elapsed_s", "ms", "timing_ms", "updated", "at", "created", "started", "finished", "time",
                 "last_seen", "first_seen", "quiet_s", "checked_at", "age_s", "mtime", "seen", "since", "calculation_ms",
                 "wall_s", "elapsed", "pid", "now"}


def clean(value, key=""):
    if key in VOLATILE_KEYS and not isinstance(value, (dict, list)):
        return None if value is None else f"<{key}>"
    if key == "id" and isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value):
        return "<id>"  # of a collision check: it names the version of the program
    if key == "version" and value == VERSION:
        return "0.1.0"  # what the program was called when the answers were recorded
    if key in ("freecad", "solidcraft") and isinstance(value, dict) and "available" in value:
        return "<this computer>"  # another computer has other CAD programs, or none
    if key == "host" and value == socket.gethostname():
        return "<this computer>"
    if isinstance(value, dict):
        return {k: clean(v, k) for k, v in value.items()}
    if isinstance(value, list):
        return [clean(v) for v in value]
    if isinstance(value, str):
        for pattern, name in VOLATILE:
            value = pattern.sub(name, value)
    return value


def short(value):
    """A long list or text as its length, both ends and a digest, so that the recordings stay small."""
    if isinstance(value, dict):
        return {k: short(v) for k, v in value.items()}
    if isinstance(value, list):
        text = json.dumps(value, sort_keys=True) if len(value) > 5 else ""
        if len(text) > 6000:
            rounded = json.loads(text, parse_float=lambda n: float(f"{float(n):.9g}"))
            return {"length": len(value), "first": [short(v) for v in value[:3]], "last": [short(v) for v in value[-2:]],
                    "digest": hashlib.sha256(json.dumps(rounded, sort_keys=True).encode()).hexdigest()[:16]}
        return [short(v) for v in value]
    if isinstance(value, str) and len(value) > 6000:
        return {"length": len(value), "first": value[:300], "digest": hashlib.sha256(value.encode()).hexdigest()[:16]}
    return value


def differences(a, b, at=""):
    """Paths where two answers differ. Numbers compare as numbers; the order of keys does not count."""
    number = lambda v: isinstance(v, (int, float)) and not isinstance(v, bool)
    if number(a) and number(b):
        return [] if a == b or math.isclose(a, b, rel_tol=1e-9, abs_tol=1e-9) else [(at, a, b)]
    if type(a) is not type(b):
        return [(at, a, b)]
    if isinstance(a, dict):
        out = []
        for k in {**a, **b}:
            if k not in a or k not in b:
                out.append((f"{at}.{k}", a.get(k, "<absent>"), b.get(k, "<absent>")))
            else:
                out += differences(a[k], b[k], f"{at}.{k}")
        return out
    if isinstance(a, list):
        if len(a) != len(b):
            return [(at + ".length", len(a), len(b))]
        return [d for i, (x, y) in enumerate(zip(a, b)) for d in differences(x, y, f"{at}[{i}]")]
    return [] if a == b else [(at, a, b)]


def page(row):
    """A file of the front end: that it is served counts, not what is in it today."""
    path = (row.get("request") or {}).get("path", "/api/")
    return not path.startswith("/api/") and row["answer"].get("status") == 200


def slim(row):
    answer = row["answer"]
    if page(row):
        answer = {"status": 200, "type": answer["headers"].get("content-type")}
    return short(clean(answer))


def copy_project(target, files):
    names = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, check=True, capture_output=True).stdout.decode().split("\0")
    for name in names:
        if not name or name.startswith(("rust/", "frontend/", "models/", "demo/")) or not (ROOT / name).is_file():
            continue
        (target / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / name, target / name)
    # The settings read from the owner's controller stay out. The axis limits in docs/ are used then.
    for path in (target / "research/masso").glob("controller-settings-*"):
        path.unlink()
    for name, text in files.items():
        (target / name).parent.mkdir(parents=True, exist_ok=True)
        (target / name).write_text(text)
    (target / "out").mkdir()
    shutil.rmtree(target / "web/next", ignore_errors=True)
    (target / "web/next/assets").mkdir(parents=True)
    (target / "web/next/index.html").write_text("<!doctype html><title>next</title><script type=module src=/next/assets/index-a1b2c3.js></script>")
    (target / "web/next/assets/index-a1b2c3.js").write_text("export {}\n")


def answers(group, files):
    here = folder()
    (here / "project").mkdir()
    copy_project(here / "project", files)
    env = {k: v for k, v in os.environ.items() if not k.startswith("MILLROOM_")}
    done = subprocess.run([*ALONE, sys.executable, "-m", "tests.steps", here / "project", here / "answers.json", SERVER, group],
                          env={**env, "PYTHONDONTWRITEBYTECODE": "1", "PYTHONPATH": str(ROOT)}, cwd=ROOT, capture_output=True, text=True)
    if done.returncode:
        raise AssertionError(done.stderr[-3000:])
    return json.loads((here / "answers.json").read_text())


@unittest.skipUnless(shutil.which("unshare"), "needs unshare: the steps run without a network")
class Answers(unittest.TestCase):
    maxDiff = None

    def compare(self, group):
        path = GOLDEN / f"{group}.json.gz"
        if RECORD:
            names = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, check=True, capture_output=True).stdout.decode().split("\0")
            files = {n: (ROOT / n).read_text() for n in names if INPUTS.fullmatch(n)}
            rows = [{"name": r["name"], "answer": slim(r)} for r in answers(group, files)]
            GOLDEN.mkdir(exist_ok=True)
            text = json.dumps({"files": files, "steps": rows}, ensure_ascii=False, separators=(",", ":"))
            path.write_bytes(gzip.compress(text.encode(), mtime=0))
            return
        golden = json.loads(gzip.decompress(path.read_bytes()))
        rows = answers(group, golden["files"])
        self.assertEqual([r["name"] for r in rows], [r["name"] for r in golden["steps"]])
        for want, row in zip(golden["steps"], rows):
            with self.subTest(row["name"]):
                found = [d for d in differences(want["answer"], slim(row)) if not re.search(row.get("allow") or r"(?!)", d[0])]
                self.assertFalse(found, "\n".join(f"{at}\n  recorded {str(a)[:300]}\n  now      {str(b)[:300]}" for at, a, b in found[:8]))

    def test_http(self):
        self.compare("http")

    def test_validate(self):
        self.compare("validate")

    def test_mcp(self):
        self.compare("mcp")

    def test_command_line(self):
        self.compare("cli")

    def test_tools_that_start_other_programs(self):
        self.compare("tools")


if __name__ == "__main__":
    unittest.main()
