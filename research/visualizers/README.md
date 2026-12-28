# Millroom visualization research · 20 December 2026

Keep the MASSO interpreter and the Three.js renderer separate. A parser can identify words, a backplot can draw a path, and a stock simulator can estimate material left behind. Each answers a different question. None establishes that the real machine has clearance.

## What we tested locally

Ran [CNCjs gcode-toolpath](https://github.com/cncjs/gcode-toolpath) 3.0.0 against all 11 intact NC originals. The package and [gcode-parser](https://github.com/cncjs/gcode-parser) 2.2.0 are MIT licensed. The former recognized one arc in hole.nc. For 1001, egg and Lightsaber it returned 20,775, 19,640 and 129,415 line callbacks respectively. No callback exposed a changing A coordinate. A control program with G0 X1 A90 followed by G1 A180 F60 yielded identical XYZ endpoints on the second block. Counting callbacks would miss this failure. Use the parser as an independent token comparison and the path library as an XYZ reference only. Neither was added to Millroom's runtime.

To repeat from the repository root with a temporary installation and the private archive present, run

```sh
tmp=$(mktemp -d)
npm install --prefix "$tmp" --ignore-scripts gcode-toolpath@3.0.0 gcode-parser@2.2.0
NODE_PATH="$tmp/node_modules" node research/visualizers/compare.cjs
```

Columns are filename, line callbacks, arc callbacks, changed A callbacks and largest absolute A callback value. No program is sent to a web service.

## Candidates to evaluate for local integration

1. [three-mesh-bvh](https://github.com/gkjohnson/three-mesh-bvh) · MIT. First choice for fast fixture and machine mesh queries. Pin a release compatible with our vendored Three.js, retain notices and test the same Three instance throughout. Build trees on rigid parts once, transform the tool and holder into each part's local frame, then query candidate triangles. Test both containment and crossing. A query at each endpoint can miss a clamp in between. Require conservative swept bounds and angular subdivision, including fixtures rotating with the chuck. Keep unknown geometry blocked.
2. [Manifold](https://github.com/elalish/manifold) · Apache-2.0. Benchmark its WASM solid subtraction on a known watertight blank and cutter sweep. Compare residual volume to a simple analytic slot. Batch operations in a worker and checkpoint for rewind. Measure latency and memory before attempting 129k blocks. A height map is cheaper for top-down cuts but loses undercuts. Use a volumetric reference for rotary cuts. Check dependencies and retain applicable license and notice files before redistribution.
3. [CAMotics](https://github.com/CauldronDevelopmentLLC/CAMotics) · GPL, three-axis simulator. Evaluate separately on the eight XYZ jobs with explicit tools and stock. Compare extents, plunge depths and remaining material. Check which commands its interpreter actually accepted. Keep its licensing and controller assumptions separate from the browser bundle.

## Design references

- [LinuxCNC GEOMETRY](https://linuxcnc.org/docs/html/config/ini-config.html) makes transform order explicit. Record axis order, sign, centerline and work zero per setup. Test a marked point at 0°, ±90°, 360° and two full turns with simultaneous X travel.
- [MASSO rotary quick start](https://docs.masso.com.au/quick-start-guides/rotary-axis) distinguishes angular feeds and combined moves. Display the programmed F word for rotary jobs. Playback is indexed by blocks. Do not derive a cycle time from XYZ distance alone.
- [NC Viewer](https://ncviewer.com/) shows separate angular DROs and orientation controls. [Discriminator](https://www.cncedit.com/) links geometry and code in both directions. Add segment picking with original line numbers and a distinct machine-coordinate event list.
- [NCSIMUL](https://hexagon.com/products/ncsimul) is a reference for machine-level verification. Compare stock, fixtures, tool assembly, moving components and postprocessed commands separately. These product pages are design references only. No private files were shared or commercial code copied.

Next acceptance cases should include a holder contacting a jaw while the tip clears, a clamp crossed between endpoints, reversed A, an offset centerline and an unknown G53 gap. Require the exact line and involved parts in each finding.

## Vendored local engines · 20 December 2026

Millroom vendors [three-mesh-bvh](https://github.com/gkjohnson/three-mesh-bvh) 0.10.1 (MIT) against the existing Three.js 0.180.0 module, and [Manifold](https://github.com/elalish/manifold) 4.0.0 WASM (Apache-2.0). Notices sit beside the copies in `web/vendor`. The BVH build imports `./three.module.js` so the page keeps one Three instance. Collision uses crossing and containment queries on sampled poses, including inverse-A rotary frames. Long programs use coarser samples. Remaining-stock CSG is handed to FreeCAD when installed, otherwise to SolidCraft. Millroom visualizes the returned mesh. Manifold remains in the tree as a previous kernel and is not the authority. CAMotics remains an optional external three-axis comparator and is not in the browser bundle.

## CAD remaining-stock handoff · 21 December 2026

`GET /api/cad` reports FreeCAD and SolidCraft. `POST /api/stock` accepts an archive index or a job plus NC source, mill-reviews the program, builds flat-endmill cutter samples, and asks the CAD kernel to subtract them from the blank. The response is a remaining mesh, volumes, mill-review status and limitations. On this date the workshop machine had FreeCAD 1.1.4 and SolidCraft 0.54.1. A missing kernel is an error. No mesh is invented.
