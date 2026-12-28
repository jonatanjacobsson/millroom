"""The programs of `millroom render-tests` with their finished geometry, worked out here and not by the program."""
import json
import math

from tests.core import ROOT, program_from

CASES = ("groove", "pocket", "circle", "sector", "indexed", "flutes")
ROTARY = ("sector", "indexed", "flutes")


def read(path):
    return json.loads((ROOT / path).read_text())


def fixture(name):
    """(job, program, rotary)"""
    job = read("examples/setup.json")
    job.update(synthetic=True, brief="Synthetic render test " + name, fixtures=[])
    if name != "groove":
        job.pop("rectangle")
    if name in ROTARY:
        job.update(stock=[0, -10, -10, 36, 10, 10], source=(ROOT / f"examples/render/{name}.nc.draft.txt").read_text())
        return job, job["source"], True
    if name != "groove":
        job.update(read(f"examples/{name}.json"))
    return job, program_from(job), False


def reference_volume(name):
    corners = (4 - math.pi) * 3**2
    if name == "pocket":
        return (30 * 20 - corners) * 2
    if name == "groove":
        return (46 * 31 - corners - 34 * 19) * 2
    if name == "circle":
        return math.pi * 8**2 * 2
    # The cylinder surface above each flat-bottom capsule, integrated.
    total = 0
    for i in range(2000):
        y = (i + 0.5) * 6 / 2000 - 3
        top = math.sqrt(100 - y * y)
        chord = 2 * math.sqrt(9 - y * y)
        if name == "sector":
            total += chord * (top - 8)
        elif name == "indexed":
            total += chord * (2 * top - 15)
        else:
            total += (19 + 2 * chord) * (top - 8)
    # A quarter turn adds a quarter-annulus across the tool width.
    return total * 6 / 2000 + (54 * math.pi if name == "sector" else 0)
