"""Records tests/long.json: answers of a given millroom-core for programs long enough to be checked in parts.
python3 rust/crates/validate/tests/make_long.py MILLROOM_CORE   (from the repository root)
Recorded with the program before the walk was divided among threads (2026-12-23)."""
import json, math, pathlib, subprocess, sys

ROOT = pathlib.Path(__file__).parents[4]
TB = dict(tip="tapered_ball", tip_radius=0.8, angle_deg=4.5)
LIMITS = dict(feed=dict(X=8000, Y=8000, Z=3000, A=8000), travel=dict(X=[-5, 1250], Y=[-5, 1250], Z=[-150, 60]), source="made up")


def tool(diameter, stickout, flute, **more):
    return dict(name="t", diameter=diameter, flute=flute, stickout=stickout, holder=32, shank=6, rpm_limit=24000, center_cut=True, **{"tip": "flat", **more})


def rotary():
    """Roughing, a spiral, a wave with a tapered tool; short tools, a rapid through the stock, a stopped spindle."""
    g = ["G21 G90", "T1 M6", "M3 S12000", "G0 X0 Y0 Z40 A0"]
    a = 0
    for z in (17, 14, 11):
        for i in range(9):
            g += [f"G0 X{4 + i * 4.5:.3f} Z30", f"G1 Z{z} F300", f"G1 A{a + 400} F2000"]
            a += 400
            g.append("G0 Z30")
    g += ["G0 X10 Z14", "G0 X34 Z9", "G0 Z30", "T2 M6", "M3 S12000", "G0 X4 Z30", "G1 Z12 F300"]
    for i in range(360):
        t = i / 360
        g.append(f"G1 X{4 + 40 * t:.3f} Y{1.5 * math.sin(i / 9):.3f} Z{9.5 + 2.5 * math.cos(i / 25):.3f} A{a + i * 11:.3f} F1500")
    g += ["M5", "G1 X20 Z6 F500", "G0 Z40", "T9 M6", "G0 X5", "M30"]
    tools = {"1": tool(6, 14, 8), "2": tool(5.4, 16, 10, **TB)}
    return "\n".join(g), dict(stock=[0, -20, -20, 50, 20, 20], fixtures=[], start=[0, 0, 60], tools=tools), True


def planar():
    g = ["G21 G90", "T1 M6", "M3 S12000", "G0 X0 Y0 Z10"]
    for z in (-3, -8, -13):
        g += ["G0 X5 Y5", f"G1 Z{z} F300"]
        for i in range(24):
            g += [f"G1 X{115 if i % 2 == 0 else 5} F2000", f"G1 Y{5 + (i + 1) * 3}"]
        g.append("G0 Z10")
    g += ["G0 X60 Y40", "G0 Z-5", "G0 X100", "G0 Z10", "T2 M6", "M3 S12000", "G0 X5 Y5 Z5"]
    g += [f"G1 X{5 + i * 0.3:.3f} Y{40 + 25 * math.sin(i / 20):.3f} Z{-10 + 6 * math.cos(i / 13):.3f} F1500" for i in range(360)]
    g += ["G0 Z10", "M30"]
    tools = {"1": tool(6, 16, 8), "2": tool(3, 14, 8, tip="ball")}
    return "\n".join(g), dict(stock=[0, 0, -18, 120, 80, 0], fixtures=[[50, 60, -18, 70, 78, 6]], start=[0, 0, 20], tools=tools), False


def main():
    read = lambda p: json.loads((ROOT / p).read_text())
    fixed = dict(geometry=read("web/setup-geometry.json"), index=read("docs/gcodes.json"), machine={"name": "test"}, limits=LIMITS, options=dict(margin_mm=1.0))
    out = []
    for name, (nc, job, turns) in dict(rotary=rotary(), planar=planar()).items():
        request = dict(fixed, nc=nc, job=job, rotary=dict(unit=read("research/rotary/dimensions.json")) if turns else None)
        p = subprocess.run([*sys.argv[1:], "validate"], input=json.dumps(request), capture_output=True, text=True, check=True)
        out.append(dict(name=name, request=request, answer=json.loads(p.stdout)))
        s = out[-1]["answer"]["stats"]
        print(name, len(nc), "characters,", s["poses"], "positions,", [(g["code"], g["kind"], g["count"]) for g in out[-1]["answer"]["groups"]])
    pathlib.Path(__file__).with_name("long.json").write_text(json.dumps(out, separators=(",", ":")) + "\n")


main()
