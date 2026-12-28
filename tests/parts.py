"""Made-up parts and a complete made-up machine profile that several tests share."""
import math


TOOL = {
    "name": "Fixture cutter",
    "diameter": 6,
    "flute": 12,
    "stickout": 22,
    "holder": 32,
    "rpm_limit": 12000,
    "center_cut": True,
}
CUT = {"stepdown": 2, "clearance": 5, "rpm": 8000, "feed": 300, "plunge": 90}
PROFILE = {
    "controller": "G3-Touch-12345",
    "firmware": "5-Axis v5.09",
    "installed_tool": "Fixture cutter",
    "setup_source": "Unit test only",
    "g54_tool_center_bounds_mm": {"X": [-20, 700], "Y": [-20, 600], "Z": [-15, 50]},
    "clearance_z_mm": 5,
    "lowest_tip_z_mm": -13,
    "max_feed_mm_min": 1000,
    "max_plunge_mm_min": 300,
    "rpm_range": [8000, 12000],
}


def pocket(**extra):
    return dict(kind="pocket", x=30, y=20, width=40, height=30, depth=4, stepover=2.4, **CUT) | extra


def circle(x, y, **extra):
    return dict(kind="circle", x=x, y=y, diameter=6, depth=10.3, stepover=2.4, **CUT) | extra


def profile(**extra):
    return dict(kind="profile", x=20, y=20, width=40, height=30, depth=10, **CUT) | extra


def job(**extra):
    base = {
        "brief": "Unit test plate",
        "material": "Test stock",
        "stock": [0, 0, -10, 100, 70, 0],
        "fixtures": [],
        "tool": dict(TOOL),
    }
    return base | extra


HOLES = [(8, 8), (92, 8), (8, 62), (92, 62)]


def plate(**extra):
    ops = [pocket(name="pocket")]
    ops += [circle(x, y, name=f"hole {i}") for i, (x, y) in enumerate(HOLES, 1)]
    return job(operations=ops, breakthrough_allowance_mm=0.3) | extra


def sheet(parts=None, **extra):
    part = dict(name="a", x=12, y=12, width=60, height=40,
                holes=[{"x": 22, "y": 22, "diameter": 6}])
    return dict(kind="sheet", thickness=10, parts=parts or [part], **CUT) | extra


def framed(*extra, **top):
    """The plate with its pocket and holes, cut out of a larger blank last."""
    ops = [pocket(name="pocket", x=40, y=30)]
    ops += [
        circle(x, y, name=f"hole {i}")
        for i, (x, y) in enumerate([(18, 18), (102, 18), (18, 72), (102, 72)], 1)
    ]
    ops.append(profile(name="outline", x=10, y=10, width=100, height=70, depth=10.3))
    ops += extra
    return job(stock=[0, 0, -10, 120, 90, 0], operations=ops, breakthrough_allowance_mm=0.3) | top


# What a 6 mm cutter takes, worked out by hand
R = 3
D = 2 * R


def kerf(width, height, depth, corner=0):
    """Volume of the band one cutter wide around a rounded rectangle."""
    around = 2 * (width + height) - 8 * corner + 2 * math.pi * corner
    return (around * D + math.pi * D * D) * depth


def tab(length=10, height=3):
    return (length * D - math.pi * R * R) * height


def toolbox():
    """(shape, stock) of an open toolbox, 300 x 150 x 100 mm in 12 mm plywood: six parts, two of them with a round top."""
    def part(name, kind, x, y, width, height, top, radius=0.0):
        holes = [{"x": x + a, "y": y + b, "diameter": 6.0} for b in (12.0, top) for a in (12.0, width - 12)]
        return {"name": name, "profile": kind, "x": x, "y": y, "width": width, "height": height, "radius": radius, "tabs": True, "holes": holes}

    parts = [part("bottom", "rect", 18.0, 18.0, 300.0, 150.0, 138.0), part("handle", "rounded_rect", 334.0, 18.0, 276.0, 40.0, 28.0, 6.0),
             part("side-front", "rect", 18.0, 184.0, 276.0, 100.0, 88.0), part("side-back", "rect", 310.0, 184.0, 276.0, 100.0, 88.0),
             part("gable-left", "gable", 18.0, 300.0, 150.0, 175.0, 88.0), part("gable-right", "gable", 184.0, 300.0, 150.0, 175.0, 88.0)]
    return dict(kind="sheet", thickness=12.0, breakthrough=0.4, stepdown=4, clearance=5, rpm=8000, feed=300, plunge=90,
                tab_width=10, tab_height=3, parts=parts), [0, 0, -12.0, 628.0, 493.0, 0]


def tabbed_volume(parts, thickness):
    """What the outlines and holes of sheet parts take away: a straight side of 80 mm or more has two tabs, a shorter one has one."""
    total = 0
    for p in parts:
        w, h, r = p["width"], p["height"], p.get("radius") or 0
        if p.get("profile") == "gable":  # the top is half a circle
            sides, around = [w, h - w / 2, h - w / 2], w + 2 * (h - w / 2) + math.pi * w / 2
        else:
            sides, around = [w - 2 * r] * 2 + [h - 2 * r] * 2, 2 * (w + h) - 8 * r + 2 * math.pi * r
        total += (around * D + math.pi * D * D) * thickness - sum(2 if s >= 80 else 1 for s in sides) * tab()
        total += len(p.get("holes") or []) * math.pi * R * R * thickness
    return total
