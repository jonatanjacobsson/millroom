"""Made-up programs for the review: profiles, facts that hold for every report, and a generator of strange programs."""
import math
import os
import random
import re

from tests.core import call, index, read

INDEX = index()


def tight_profile():
    """Filled profile with tight limits so every profile check can fire."""
    return {
        "setup_source": "synthetic rust-review test profile",
        "installed_tool": "Test 6 mm flat end mill",
        "firmware": "5-Axis v5.09",
        "g54_tool_center_bounds_mm": {"X": [-20, 120], "Y": [-20, 120], "Z": [-10, 30]},
        "clearance_z_mm": 3,
        "lowest_tip_z_mm": -3,
        "max_feed_mm_min": 600,
        "max_plunge_mm_min": 150,
        "rpm_range": [8000, 12000],
    }


def profiles():
    return {"empty": {}, "machine": read("machine.json"), "tight": tight_profile()}


def review_file(source, cfg, path=None):
    """(report, None) or (None, the error in words). `path` is where the program lies, for its subprograms."""
    request = {"source": source, "cfg": cfg, "source_path": None if path is None else os.path.abspath(path), "index": INDEX}
    try:
        return call("review", request), None
    except ValueError as exc:
        return None, str(exc)


def invariants(report):
    """Facts that hold for any valid report."""
    problems = []
    if not isinstance(report, dict):
        return ["report is not an object"]
    if report.get("status") not in ("BLOCKED", "MANUAL REVIEW"):
        problems.append(f"status {report.get('status')!r}")
    if (report.get("errors") or report.get("missing")) and report.get("status") != "BLOCKED":
        problems.append("findings present but status is not BLOCKED")
    if report.get("status") == "MANUAL REVIEW" and (report.get("errors") or report.get("missing")):
        problems.append("MANUAL REVIEW with findings")
    trace = report.get("trace")
    if isinstance(trace, dict) and trace.get("stopped") and not report.get("errors"):
        problems.append("trace stopped without a finding")
    if isinstance(trace, dict) and trace.get("complete") and trace.get("stopped"):
        problems.append("trace both complete and stopped")

    def walk(value, where):
        if isinstance(value, float) and not math.isfinite(value):
            problems.append(f"non-finite number at {where}")
        elif isinstance(value, dict):
            for k, v in value.items():
                walk(v, f"{where}.{k}")
        elif isinstance(value, list):
            for i, v in enumerate(value):
                walk(v, f"{where}[{i}]")

    walk(report, "$")
    return problems


# ---------------------------------------------------------------- generator
WEIRD_CHARS = [
    "\u017f",  # long s: str.upper() gives ASCII S
    "\u0131",  # dotless i: upper() gives ASCII I
    "\u00df",  # sharp s: upper() gives SS
    "\ufb00", "\ufb01",
    "\u2028", "\u2029", "\x85", "\x0b", "\x0c", "\x1c", "\r", "\t", "\u00a0", "\ufeff", "\x00",
    ";", "(", ")", "%", "#", "[", "]", "$", "\u00e5", "\u2212", "\u0660",
]
NUMBER_JUNK = ["1e5", "99999999999999999999", "-0", ".", "+", "-", "..5", "1.2.3", "00012", "1e", "٣", "0x10", "--1", "+-1"]
CODES = [
    "G0", "G1", "G2", "G3", "G4", "G10", "G17", "G18", "G19", "G20", "G21", "G28", "G30", "G38.2", "G40",
    "G41", "G42", "G43", "G49", "G53", "G54", "G55", "G59", "G64", "G73", "G80", "G81", "G82", "G83", "G90",
    "G91", "G91.1", "G92", "G93", "G94", "G98", "G99", "G54.1", "G200", "M0", "M1", "M2", "M3", "M5", "M6",
    "M7", "M8", "M9", "M30", "M98", "M99", "M3 S0", "T1", "T2 M6", "S0", "S500", "S30000", "F0", "F-5",
    "H1", "P1", "Q2", "L3", "K2", "D1", "E1", "B5", "C5", "U1", "V1", "W1",
]


class Gen:
    """Generates plausible MASSO-style programs. State is tracked loosely so arcs close."""

    def __init__(self, rng):
        self.r = rng
        self.x = self.y = 0.0
        self.z = 5.0
        self.lost = False
        self.weird = rng.random() < 0.3

    def num(self, lo, hi, digits=3):
        v = round(self.r.uniform(lo, hi), digits)
        return 0.0 if v == 0 else v

    @staticmethod
    def f(v):
        s = f"{v:.4f}".rstrip("0").rstrip(".")
        return s if s not in ("-0", "") else "0"

    def header(self):
        r = self.r
        lines = []
        mods = ["G21" if r.random() < 0.8 else "G20", "G90" if r.random() < 0.97 else "G91", "G17", "G54"]
        if r.random() < 0.15:
            r.shuffle(mods)
        if r.random() < 0.1:
            mods.pop(r.randrange(len(mods)))
        if r.random() < 0.15:
            lines.append("%")
        lines.append(" ".join(mods))
        return lines

    def reestablish(self):
        self.lost = False
        self.x, self.y, self.z = self.num(0, 80), self.num(0, 80), 5.0
        return f"G90 G0 Z5\nG0 X{self.f(self.x)} Y{self.f(self.y)}"

    def block(self):
        r = self.r
        f = self.f
        if self.lost:
            return self.reestablish()
        choice = r.random()
        if choice >= 0.86 and not self.weird:
            choice = r.random() * 0.86
        if choice < 0.14:
            self.x, self.y = self.num(-30, 130), self.num(-30, 130)
            return f"G0 X{f(self.x)} Y{f(self.y)}"
        if choice < 0.22:
            self.z = self.num(-6, 8)
            return f"G0 Z{f(self.z)}"
        if choice < 0.36:
            self.x, self.y = self.num(-30, 130), self.num(-30, 130)
            return f"G1 X{f(self.x)} Y{f(self.y)} F{r.choice([90, 300, 500, 700, 1500])}"
        if choice < 0.44:
            self.z = self.num(-5, 6)
            return f"G1 Z{f(self.z)} F{r.choice([60, 120, 200, 400])}"
        if choice < 0.60:
            return self.arc()
        if choice < 0.66:
            return r.choice([f"S{r.choice([0, 500, 8000, 10000, 12000, 15000])} M3", "M3", "M5", "M8", "M9"])
        if choice < 0.74:
            return self.cycle()
        if choice < 0.77:
            dx = r.choice([-3, 2, 7])
            self.x += dx
            return f"G91\nG1 X{dx} F300\nG90"
        if choice < 0.79:
            return r.choice(["G20", "G21"])
        if choice < 0.82:
            pick = r.choice(["G92 X0 Y0", "G53 G0 Z0", "G28 Z0", "G28 G91 Z0", "G53 G0 X0 Y0"])
            if pick.startswith("G92"):
                self.x = self.y = 0.0
            else:
                self.lost = True
            return pick
        if choice < 0.86:
            return r.choice(["(comment)", "(a (nested) comment)", "; semicolon", "MSG hello", "N10", "(x; y)", ""])
        if choice < 0.88:
            return r.choice(["T1 M6", "T2", "M6", "M0", "M1", "G4 P1", "G43 H1 Z5", "G49", "G64", "G40", "G94", "G93"])
        if choice < 0.905:
            return r.choice(["M98 P1", "M98 P2 L2", "M98 P3", "M99", "M98 P1 L101", "M98 P1.5"])
        if choice < 0.92:
            return r.choice(["G41", "G42", "G73", "G10", "M7", "G82", "G38.2 Z-5 F50"])
        return r.choice(CODES) + (f" X{f(self.num(-5, 50))}" if r.random() < 0.5 else "")

    def arc(self):
        r = self.r
        f = self.f
        radius = self.num(1, 30)
        direction = r.choice(["G2", "G3"])
        plane = r.choice(["G17"] * 5 + ["G18", "G19"])
        pre = f"{plane}\n" if plane != "G17" else ""
        post = "\nG17" if plane != "G17" else ""
        pos = {"G17": (self.x, self.y), "G18": (self.x, self.z), "G19": (self.y, self.z)}[plane]
        names = {"G17": ("X", "Y", "I", "J"), "G18": ("X", "Z", "I", "K"), "G19": ("Y", "Z", "J", "K")}[plane]
        if r.random() < 0.5:  # center offsets, endpoint on the circle
            i = round(r.uniform(-radius, radius), 3)
            j = round(math.copysign(math.sqrt(max(radius**2 - i**2, 0)), r.choice([-1, 1])), 3)
            cx, cy = pos[0] + i, pos[1] + j
            rr = math.hypot(i, j)
            if r.random() < 0.15:
                ex, ey = pos
            else:
                a0 = math.atan2(pos[1] - cy, pos[0] - cx)
                a1 = a0 + r.uniform(0.1, 6.0)
                ex, ey = cx + rr * math.cos(a1), cy + rr * math.sin(a1)
            ex, ey = round(ex, 3), round(ey, 3)
            words = f"{names[0]}{f(ex)} {names[1]}{f(ey)} {names[2]}{f(i)} {names[3]}{f(j)}"
        else:  # R word, quarter circle
            ex = round(pos[0] + r.choice([-1, 1]) * radius, 3)
            ey = round(pos[1] + r.choice([-1, 1]) * radius, 3)
            words = f"{names[0]}{f(ex)} {names[1]}{f(ey)} R{f(radius if (r.random() > 0.08 or not self.weird) else -radius)}"
        if plane == "G17":
            self.x, self.y = ex, ey
            if r.random() < 0.2:
                self.z = self.num(-4, 4)
                words += f" Z{f(self.z)}"
        elif plane == "G18":
            self.x, self.z = ex, ey
        else:
            self.y, self.z = ex, ey
        return f"{pre}{direction} {words} F{r.choice([100, 300, 600])}{post}"

    def cycle(self):
        r = self.r
        f = self.f
        code = r.choice(["G81", "G81", "G83", "G83", "G80", "G98 G81", "G99 G81", "G99 G83", "G98", "G99"])
        if code in ("G80", "G98", "G99"):
            return code + "\nG0 Z5\nG1 X0 Y0 F300" if code == "G80" else code
        self.x, self.y = self.num(0, 100), self.num(0, 100)
        words = f"{code} X{f(self.x)} Y{f(self.y)} Z{f(self.num(-8, 1))} R{f(self.num(0, 4))}"
        if "G83" in code and r.random() < 0.95:
            words += f" Q{f(self.num(0.5, 4))}"
        if r.random() < 0.9:
            words += f" F{r.choice([50, 120, 300])}"
        if r.random() < 0.1:
            words += f" K{r.choice([2, 3, 0, 1.5])}"
        self.z = 5.0  # unknown after a cycle; the program returns to clearance
        return words + "\nG80\nG0 Z5"

    def program(self):
        r = self.r
        lines = self.header()
        if r.random() < 0.95:
            self.x, self.y, self.z = self.num(0, 20), self.num(0, 20), 5.0
            lines += ["G0 Z5", f"G0 X{self.f(self.x)} Y{self.f(self.y)}"]
            if r.random() < 0.9:
                lines.append(f"S{r.choice([8000, 10000, 12000, 6000])} M3")
        for _ in range(r.randrange(2, 40)):
            lines.append(self.block())
        if r.random() < 0.9:
            lines += ["M5", "M30"]
        if r.random() < 0.05:
            lines.append("G1 X1")
        sep = r.choice(["\n"] * 8 + ["\r\n", "\u2028", "\n\n"])
        return sep.join(lines) + "\n"


def mutate(rng, src):
    """Apply 1-3 random edits at character, token and line level."""
    for _ in range(rng.randint(1, 3)):
        what = rng.randrange(11)
        lines = src.split("\n")
        if what == 0 and src:
            i = rng.randrange(len(src))
            src = src[:i] + src[i + 1:]
        elif what == 1:
            i = rng.randrange(len(src) + 1)
            src = src[:i] + rng.choice(WEIRD_CHARS) + src[i:]
        elif what == 2 and lines:
            i = rng.randrange(len(lines))
            lines.insert(i, lines[i])
            src = "\n".join(lines)
        elif what == 3 and len(lines) > 1:
            i, j = rng.randrange(len(lines)), rng.randrange(len(lines))
            lines[i], lines[j] = lines[j], lines[i]
            src = "\n".join(lines)
        elif what == 4:
            i = rng.randrange(len(lines) + 1)
            lines.insert(i, rng.choice(CODES) + (f" X{rng.randint(-50, 150)}" if rng.random() < 0.5 else ""))
            src = "\n".join(lines)
        elif what == 5:
            nums = list(re.finditer(r"[-+]?\d+(?:\.\d*)?", src))
            if nums:
                m = rng.choice(nums)
                src = src[:m.start()] + rng.choice(NUMBER_JUNK + [str(rng.randint(-500, 50000)), "0"]) + src[m.end():]
        elif what == 6 and lines:
            i = rng.randrange(len(lines))
            lines[i] = lines[i].lower() if rng.random() < 0.5 else lines[i].replace(" ", "")
            src = "\n".join(lines)
        elif what == 7:
            i = rng.randrange(len(src) + 1)
            src = src[:i] + " " + rng.choice("ABCDEHIJKLNPQRSTUVWXYZ") + str(rng.randint(0, 99)) + src[i:]
        elif what == 8 and lines:
            i = rng.randrange(len(lines))
            lines[i] = "(" + lines[i] if rng.random() < 0.5 else lines[i] + " ;" + lines[i]
            src = "\n".join(lines)
        elif what == 9 and lines:
            del lines[rng.randrange(len(lines))]
            src = "\n".join(lines)
        elif what == 10:
            src = src.replace("\n", rng.choice(["\r\n", "\r", "\u2028", "\x0b", "\x85", "\n\n"]), rng.randint(1, 3))
    return src


def make_case(seed):
    """Deterministic (source, profile_name) for a seed."""
    rng = random.Random(seed)
    src = Gen(rng).program()
    if rng.random() < 0.5:
        src = mutate(rng, src)
    name = rng.choice(["tight", "tight", "tight", "machine", "empty"])
    return src, name
