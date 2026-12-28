"""Requests to `millroom-core validate`. Format: research/validate/FORMAT.md."""
from __future__ import annotations

import json
from pathlib import Path

from tests import core

ROOT = Path(__file__).resolve().parents[1]
MACHINE = ROOT / "machine.json"
GEOMETRY = ROOT / "web/setup-geometry.json"
ROTARY = ROOT / "research/rotary/dimensions.json"


def request(nc, job, rotary=None, limits=None, options=None, machine=None, geometry=None):
    """Build a validate request. geometry and machine default to the project files."""
    return {
        "nc": nc, "job": job, "rotary": rotary,
        "geometry": geometry if geometry is not None else json.loads(GEOMETRY.read_text()),
        "machine": machine if machine is not None else json.loads(MACHINE.read_text()),
        "index": core.index(),  # the review's G/M code tables
        "limits": limits, "options": options or {},
    }


LIMITS = ROOT / "docs/axis-limits.json"


def controller_limits(g54=None):
    """limits for the request from docs/axis-limits.json: per-axis feed and travel in machine
    coordinates. g54 (work offset X, Y, Z, A of THIS job) is never taken from that file: without it
    the travel limits are reported as not checked."""
    axes = json.loads(LIMITS.read_text())["axes"]
    feed = {k: axes[k]["max_feed_mm_min"] for k in "XYZ"}
    feed["A"] = axes["A"]["max_feed_deg_min"]
    travel = {k: axes[k]["travel_mm"] for k in "XYZ"}
    travel["A"] = axes["A"]["travel_deg"]
    # the manual states X 1222 mm, the controller is set to 1250: positions between them are reported as limits
    out = {"feed": feed, "travel": travel, "manual": {"X": [travel["X"][0], 1222.0]},
           "source": "docs/axis-limits.json"}
    if g54:
        out["g54"] = dict(g54)
    return out


def rotary_unit():
    """The request's `rotary` for a job on the K12-100: {"unit": research/rotary/dimensions.json}."""
    return {"unit": json.loads(ROTARY.read_text())}


def run(nc, job, **kw):
    result = core.call("validate", request(nc, job, **kw))
    result["authorizes_machining"] = False
    return result
