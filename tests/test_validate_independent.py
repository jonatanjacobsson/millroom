"""Independent examination of `millroom-core validate`, written from research/validate/CONTRACT.md and the
published response format (research/validate/FORMAT.md) only. The fault planter, the clean programs and the
brute-force reference are in tests/validate_faults.py.

Binary: VALIDATE_CORE, else MILLROOM_CORE, else the build in rust/target.
Environment: VALIDATE_SLOW=1 runs the 200,000 move programs and the larger random sets. At most 4 threads
and 4 CPUs are used (affinity is set on the child). Results of the fault run are written to
out/validate-exam/faults.json. Nothing here authorizes machining.

While the core is a stub (core.stub true) the format tests run and every detection test is skipped.
"""

import json
import os
import resource
import subprocess
import time
import unittest
from collections import Counter, defaultdict
from pathlib import Path

from tests import validate_faults as V
from tests.core import validated

ROOT = V.ROOT
OUT = ROOT / "out/validate-exam"
SLOW = bool(os.environ.get("VALIDATE_SLOW"))
CORE = Path(os.environ.get("VALIDATE_CORE") or os.environ.get("MILLROOM_CORE")
            or ROOT / "rust/target/x86_64-unknown-linux-musl/release/millroom-core")
if CORE.is_file():
    os.environ["MILLROOM_CORE"] = str(CORE)
CPUS = 4


def call_core(request, threads=4, mem_mb=None, timeout=900):
    """Run validate in a child limited to `threads` CPUs and optionally an address-space limit."""

    def limit():
        os.sched_setaffinity(0, set(sorted(os.sched_getaffinity(0))[:max(1, threads)]))
        if mem_mb:
            resource.setrlimit(resource.RLIMIT_AS, (mem_mb << 20, mem_mb << 20))

    request = dict(request)
    request["options"] = dict(request.get("options") or {}, threads=threads)
    t = time.time()
    p = subprocess.run([str(CORE), "validate"], input=json.dumps(request, allow_nan=False).encode(),
                       capture_output=True, timeout=timeout, check=False, preexec_fn=limit)
    out = json.loads(p.stdout or b"null")
    if not isinstance(out, dict):
        raise ValueError(f"validate gave no JSON object (exit {p.returncode}) {p.stderr[-300:]!r}")
    out["_wall_s"] = time.time() - t
    out["_exit"] = p.returncode
    out["_stderr"] = p.stderr.decode(errors="replace")
    return out


def validate(prog, **kw):
    req_kw = {k: kw.pop(k) for k in ("margin", "options", "limits") if k in kw}
    return call_core(V.to_request(prog, **req_kw), **kw)


def state():
    """None (no core / no command), "stub" or "live"."""
    if not CORE.is_file():
        return None
    try:
        r = validate(V.clean_straight_retracts(), threads=1)
    except Exception:
        return None
    if "error" in r:
        return None
    return "stub" if (r.get("core") or {}).get("stub") else "live"


STATE = state()
needs_core = unittest.skipUnless(STATE, "no validate core")
needs_live = unittest.skipUnless(STATE == "live", "the core is a stub or missing")


def lines_of(g):
    return V.group_lines(g)


def bad_groups(r):
    return [g for g in r.get("groups", []) if g.get("severity") in ("collision", "limit", "process")]


# ------------------------------------------------------------------------------------------ the harness
class HarnessSelf(unittest.TestCase):
    """The planter and the reference agree with each other: otherwise nothing they say about the core counts."""

    def test_clean_programs_have_no_reference_events(self):
        for prog in V.clean_programs():
            ev = V.Reference(prog.world).run(prog.text())
            self.assertEqual(ev, [], prog.name)

    def test_at_least_200_planted_faults_with_every_kind_and_position(self):
        faults = list(V.all_faults())
        self.assertGreaterEqual(len(faults), 200)
        kinds = Counter(p.truth[0]["kind"] for p in faults)
        self.assertEqual(set(kinds), set(V.KINDS))
        for kind in V.KINDS:
            self.assertGreaterEqual(kinds[kind], 5, kind)
        for p in faults:
            self.assertEqual(len(p.truth), 1)
            self.assertTrue(1 <= p.truth[0]["line"] <= p.n())

    def test_reference_finds_a_sample_of_the_planted_faults_on_the_right_line(self):
        faults = list(V.all_faults())
        for p in faults[::11]:
            t = p.truth[0]
            ev = V.Reference(p.world).run(p.text())
            self.assertTrue(any(l == t["line"] and k in V.PLANT_TO_REF[t["kind"]] for l, k in ev), (p.name, t, ev[:4]))

    def test_scoring_with_the_reference_as_response(self):
        for p in list(V.all_faults())[5::37]:
            self.assertEqual(V.score(V.reference_response(p), p.truth), ["found"], (p.name, p.truth))

    def test_scoring_reports_missed_and_wrong_line(self):
        p = V.plant(V.clean_pockets(), "nut_wall", "first")
        self.assertEqual(V.score({"groups": []}, p.truth), ["missed"])
        shifted = {"groups": [{"code": "collet_nut_fixture", "lines": [[p.truth[0]["line"] + 5, p.truth[0]["line"] + 5]]}]}
        self.assertEqual(V.score(shifted, p.truth), ["wrong_line"])


# ------------------------------------------------------------------------------------------ format
@needs_core
class Format(unittest.TestCase):
    def test_response_shape(self):
        r = validate(V.clean_pockets())
        for key in ("result", "groups", "checked", "not_checked", "stats", "authorizes_machining", "core", "review"):
            self.assertIn(key, r)
        self.assertIn(r["result"], ("CLEAN", "FINDINGS", "INCOMPLETE"))
        self.assertIs(r["authorizes_machining"], False)
        self.assertEqual(r["stats"]["moves"] > 0, True)

    def test_incomplete_whenever_something_was_not_checked(self):
        for prog in (V.clean_pockets(), V.plant(V.clean_pockets(), "nut_wall", "first")):
            r = validate(prog)
            if r["not_checked"]:
                self.assertEqual(r["result"], "INCOMPLETE")
            elif r["groups"]:
                self.assertEqual(r["result"], "FINDINGS")
            else:
                self.assertEqual(r["result"], "CLEAN")

    def test_a_stub_never_says_clean(self):
        r = validate(V.clean_pockets())
        if (r.get("core") or {}).get("stub"):
            self.assertEqual(r["result"], "INCOMPLETE")
            self.assertTrue(r["not_checked"])

    def test_malformed_requests_are_errors_not_crashes(self):
        for bad in ({}, {"nc": 5}, {"nc": "G0 X1", "job": []}):
            p = subprocess.run([str(CORE), "validate"], input=json.dumps(bad).encode(), capture_output=True)
            out = json.loads(p.stdout or b"null")
            self.assertIsInstance(out, dict)
            self.assertIn("error", out)
            self.assertNotEqual(p.returncode, -11)

    def test_groups_are_sorted_and_have_the_published_keys(self):
        r = validate(V.plant(V.clean_pockets(), "nut_wall", "first"))
        order = {"collision": 0, "margin": 1, "limit": 2, "process": 3}
        keys = [(order[g["severity"]], min(lines_of(g))) for g in r["groups"]] if r["groups"] else []
        self.assertEqual(keys, sorted(keys))
        for g in r["groups"]:
            for k in ("id", "kind", "code", "severity", "part", "target", "count", "lines", "tool", "worst", "first", "fix"):
                self.assertIn(k, g, g.get("code"))
            self.assertEqual(g["kind"], g["severity"])
            self.assertIn(g["fix"]["action"], (
                "raise_clearance", "retract_before_rapid", "reduce_stepdown", "ramp_entry", "avoid_region",
                "increase_stickout", "longer_tool", "move_fixture", "raise_plate", "reduce_feed", "ask_breakthrough",
                "define_tool", "none"))
            self.assertIsInstance(g["fix"]["needs_user"], bool)
            for a, b in g["lines"]:
                self.assertLessEqual(a, b)

    def test_same_request_same_answer_and_ids(self):
        p = V.plant(V.clean_pockets(), "rapid_clamp", "middle")
        a, b = validate(p, threads=1), validate(p, threads=4)
        strip = lambda r: json.dumps([{k: v for k, v in g.items()} for g in r["groups"]], sort_keys=True)
        self.assertEqual(strip(a), strip(b), "threads change the answer")
        self.assertEqual(a["result"], b["result"])


# ------------------------------------------------------------------------------------------ planted faults
@needs_live
class PlantedFaults(unittest.TestCase):
    def test_every_planted_fault_is_found_on_its_line(self):
        table = defaultdict(Counter)
        misses = []
        n = 0
        for prog in V.all_faults():
            r = validate(prog, threads=4)
            t = prog.truth[0]
            sc = V.score(r, prog.truth)[0]
            table[t["kind"]][sc] += 1
            n += 1
            if sc != "found":
                misses.append({"base": prog.name, "kind": t["kind"], "line": t["line"], "text": prog.lines[t["line"] - 1],
                               "outcome": sc, "groups": [(g.get("code"), g.get("lines")) for g in r["groups"]][:6]})
        OUT.mkdir(parents=True, exist_ok=True)
        (OUT / "faults.json").write_text(json.dumps({"faults": n, "per_kind": {k: dict(v) for k, v in table.items()},
                                                    "misses": misses}, indent=1))
        print(f"\nplanted faults: {n}")
        for kind in V.KINDS:
            print(f"  {kind:18s} {dict(table[kind])}")
        pending = sorted({m["kind"] for m in misses if m["outcome"] == "not_built"})
        real = [m for m in misses if m["outcome"] != "not_built"]
        if pending:
            print(f"  not built yet, not counted as misses: {pending}")
        self.assertEqual(real, [], f"{len(real)} of {n} not found, see {OUT / 'faults.json'}")
        if pending:
            self.fail(f"checks not built yet: {pending}")

    def test_faults_in_a_large_program_first_middle_last(self):
        base = V.clean_huge(moves=200000 if SLOW else 8000)
        for kind in ("rapid_stock", "nut_wall", "feed_limit", "wrong_tool"):
            for where in ("first", "middle", "last"):
                try:
                    prog = V.plant(base, kind, where)
                except LookupError:
                    continue
                r = validate(prog, threads=4, timeout=1800)
                got = V.score(r, prog.truth)
                if got == ["not_built"]:
                    continue
                self.assertEqual(got, ["found"], (kind, where, prog.truth))


# ------------------------------------------------------------------------------------------ false alarms
@needs_live
class FalseAlarms(unittest.TestCase):
    def test_clean_programs_give_no_finding_at_margin_zero(self):
        for prog in V.clean_programs():
            r = validate(prog, margin=0.0)
            self.assertEqual(bad_groups(r) + [g for g in r["groups"] if g["severity"] == "margin"
                                              and g["worst"]["depth_mm"] > r["error_mm"]["total"]], [],
                             (prog.name, [(g["code"], g["lines"]) for g in r["groups"]]))

    def test_clean_programs_have_no_collision_at_the_default_margin(self):
        for prog in V.clean_programs():
            r = validate(prog, margin=1.0)
            self.assertEqual([g for g in r["groups"] if g["severity"] == "collision"], [], prog.name)

    def test_contact_exactly_at_a_surface_is_not_a_collision(self):
        r = validate(V.clean_contacts(), margin=0.0)
        # touching may be listed as a margin inside the stated model error, never as a collision
        self.assertEqual([(g["code"], g["lines"]) for g in r["groups"]
                          if g["severity"] != "margin" or g["worst"]["depth_mm"] > r["error_mm"]["total"]], [])

    def test_a_line_that_cannot_be_read_is_never_clean(self):
        base = V.clean_raster(name="carved")
        line = next(i for i, l in enumerate(base.lines) if i > 60 and l.startswith("G1 X"))
        for text in ("G1 X30 X31 Z-60 F700", "G1 X30 Z-60 F700 F800", "G1 G0 X30 Z-60", "G41 X30", "G1 X30 ?"):
            p = base.copy()
            p.lines[line] = text
            r = validate(p)
            self.assertEqual(r["result"], "INCOMPLETE", text)
            self.assertIn(f"every line from {line + 1} to the end", [n["what"] for n in r["not_checked"]], text)

    def test_through_hole_with_and_without_the_allowance(self):
        p = V.clean_helical()
        self.assertEqual(bad_groups(validate(p)), [])
        deep = p.copy()
        deep.world = V.World(allowance=0.0)
        r = validate(deep)
        self.assertTrue(any(g["code"].endswith("_table") for g in r["groups"]), "allowance 0 must flag the through hole")

    def test_result_clean_needs_nothing_unchecked(self):
        r = validate(V.clean_pockets(), margin=0.0)
        self.assertEqual(r["groups"], [])
        self.assertEqual(r["result"], "INCOMPLETE" if r["not_checked"] else "CLEAN")


PRIVATE = ROOT / "private/masso-20261220"


@needs_live
class OwnerPrograms(unittest.TestCase):
    """Report only. The setup of these programs is unknown. Assumption used here: stock is the box that
    holds all feed moves plus 3 mm on each side, top at the highest feed Z when that is <= 0 (else 0),
    bottom 12 mm below the lowest feed Z or the table, no fixtures, tool 1 = 6 mm flat with 12 mm flute.
    Contents are never printed, only counts per code."""

    def test_counts_per_code(self):
        files = sorted(PRIVATE.glob("*.nc"))
        if not files:
            self.skipTest("no private programs")
        import re
        rows = []
        for f in files:
            text = f.read_text(errors="replace")
            pts = [(float(m.group(1)), float(m.group(2)), float(m.group(3))) for m in
                   re.finditer(r"X(-?[\d.]+)\s*Y(-?[\d.]+)\s*Z(-?[\d.]+)", text)]
            if not pts:
                rows.append((f.name, "no XYZ moves"))
                continue
            xs, ys, zs = zip(*pts)
            lo = [min(xs) - 3, min(ys) - 3, min(min(zs), 0) - 12]
            hi = [max(xs) + 3, max(ys) + 3, 0.0]
            w = V.World(stock={"kind": "box", "min": lo, "max": hi}, fixtures=[])
            prog = V.Prog(text.splitlines(), world=w, name=f.name)
            try:
                r = validate(prog, margin=0.0, limits={}, timeout=600)
                rows.append((f.name, r.get("result"), dict(Counter(g["code"] for g in r.get("groups", [])))))
            except Exception as exc:  # report, never fail on the owner's files
                rows.append((f.name, f"error {type(exc).__name__}"))
        for row in rows:
            print("private", *row)
        self.assertTrue(rows)


# ------------------------------------------------------------------------------------------ reference
@needs_live
class AgainstTheReference(unittest.TestCase):
    """Random programs. Reference events that survive a +-0.5 mm change of the fixture margin must be found;
    findings of the core must exist in the reference with the margin enlarged by 0.5 mm. Stock events are voxel
    based (0.5 mm), so only fixture, table, process and limit events are compared exactly."""

    EXACT = {"flute_fixture", "shank_fixture", "nut_fixture", "body_fixture", "plate_fixture", "table",
             "tool_undefined", "no_spindle", "feed_limit", "travel"}

    def test_random_programs(self):
        misses, extras = [], []
        for seed in range(40 if SLOW else 6):
            prog = V.random_program(seed)
            r = validate(prog, margin=0.0)
            w_in, w_out = V.World(margin=-0.5), V.World(margin=0.5)
            strict = {e for e in V.Reference(w_in).run(prog.text()) if e[1] in self.EXACT}
            loose = {e for e in V.Reference(w_out).run(prog.text()) if e[1] in self.EXACT}
            for line, kind in strict:
                if not any(line in lines_of(g) and V.matches(g, kind) for g in r["groups"]):
                    misses.append((seed, line, kind, prog.lines[line - 1]))
            for g in r["groups"]:
                kinds = [k for k in self.EXACT if V.matches(g, k)]
                if not kinds:
                    continue
                for line in lines_of(g):
                    if not any((line, k) in loose for k in kinds):
                        extras.append((seed, line, g["code"], prog.lines[line - 1]))
        print(f"\nreference comparison: {len(misses)} missed, {len(extras)} extra")
        self.assertEqual(misses, [])
        self.assertEqual(extras, [])


# ------------------------------------------------------------------------------------------ speed
@needs_live
class Speed(unittest.TestCase):
    def check(self, moves, threads, mem_mb, limit_s):
        prog = V.plant(V.clean_huge(moves=moves), "nut_wall", "middle")
        r = validate(prog, threads=threads, mem_mb=mem_mb, timeout=2 * limit_s)
        self.assertNotIn("error", r, r.get("error"))
        print(f"\n{r['stats']['moves']} moves, {threads} threads, limit {mem_mb} MB: {r['_wall_s']:.1f} s wall, "
              f"core {r['stats'].get('seconds')} s, peak {r['stats'].get('peak_mb')} MB")
        self.assertEqual(V.score(r, prog.truth), ["found"])
        self.assertLess(r["_wall_s"], limit_s)
        if r["stats"].get("peak_mb") is not None:
            self.assertLess(r["stats"]["peak_mb"], 1200)
        return r

    def test_small_jobs_under_a_second(self):
        r = validate(V.clean_pockets(), threads=4)
        self.assertLess(r["_wall_s"], 1.0)

    def test_twenty_thousand_moves_on_two_threads_in_the_memory_limit(self):
        self.check(20000, 2, 1200, 60)

    @unittest.skipUnless(SLOW, "VALIDATE_SLOW=1")
    def test_the_contract_targets_at_half_a_million_moves(self):
        self.check(500000, 4, None, 60)      # 12 threads in the contract; capped at 4 here, so allow what 4 can do
        self.check(500000, 2, 1200, 300)     # server: 2 cores, peak under 1.2 GB


# ------------------------------------------------------------------------------------------ same answer
@needs_live
class SameAnswerEverywhere(unittest.TestCase):
    def test_service_route_equals_the_core(self):
        prog = V.plant(V.clean_pockets(), "nut_wall", "first")
        job = V.to_request(prog)["job"]
        via = validated(prog.text(), job, options={"margin_mm": 0.0}, limits=V.to_request(prog)["limits"])["result"]
        direct = validate(prog, margin=0.0)
        pick = lambda r: sorted((g["code"], json.dumps(g["lines"])) for g in r["groups"])
        self.assertEqual(pick(via), pick(direct))

    @unittest.skip("the MCP tool for validate does not exist yet")
    def test_mcp_equals_the_core(self):
        pass


if __name__ == "__main__":
    unittest.main()
