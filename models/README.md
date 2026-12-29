# Machine models

| File | What it is | Made by |
| --- | --- | --- |
| `journeyman.step` | Onefinity Journeyman | Anon E. Moose, [GrabCAD](https://grabcad.com/library/onefinity-journeyman-1), with [the text that came with it](STEP-LICENSE.txt) |
| `elite.stl` | Onefinity Elite Journeyman | michael lawrence, after a Woodworker model by Anon E. Moose, [GrabCAD](https://grabcad.com/library/onefinity_elite_journeyman-1) |
| `k11-rotary.step` | CNCTOPBAOS K11-100 rotary unit | Cody Bergeron, [GrabCAD](https://grabcad.com/library/cnctopbaos-k11-100mm-4th-axis-assembly-v4-1) |
| `reference.stl`, `parts.txt`, `web/reference.bin`, `web/elite.bin` | Made from the first two, for the collision scan and `?look=classic` | |

These are not under the MIT licence. They are shared under [GrabCAD's rules for non-commercial use](https://help.grabcad.com/article/246-how-can-models-be-used-and-shared): name the maker and link to the original. Ask the maker before you sell something with them in it. The makers are GrabCAD members, not Onefinity or CNCTOPBAOS, and nothing here is approved by those companies.

The Makita router and the rotary unit in the 3D view are our own drawings, from photos and measurements.

## Journeyman motion reference
The supplied Elite STL is split by connected components into base, gantry Y, carriage X and moving Z. Assignment uses bounding boxes and component indices specific to this archive. The other archive supplies the static STEP comparison with an 80 mm mount. Both are reference geometry. The actual frame generation, tool center and mount have not been surveyed.

The user identified a Makita RT0700 / RT0701 family router. The moving head is a visual approximation with a nominal 65 mm body and illustrative bracket. Neither spindle speed control nor start via M3 is established. Do not treat generated spindle words as control of a manual router. The owner confirmed Elite Journeyman with a 48 × 32 inch nominal cutting area (1219.2 × 812.8 mm). The illustrated grid has 2-inch spacing. Stock is centered on model XY (765.75,440) mm with bottom at model Z28. The stock top is G54 Z0. The viewer warns about cutter radius beyond this centered footprint. This is not a measured work offset. Playback follows programmed feed and plunge rates times segment distance. Rapid rates, missing feeds and rotary units stay unverified. The unknown first approach is omitted and the known path is shown through solid stock. After load, a local three-mesh-bvh scan checks the illustrative cutter, holder, fixtures and bed meshes, and FreeCAD or SolidCraft computes the remaining solid. Millroom only draws the returned mesh. Remaining hides the path overlay so the finished solid is visible; Path turns the moves back on. These checks use estimated geometry. They do not establish travel, kinematic feasibility or machine clearance. A blocked job can be inspected but never dispatched.

Rebuild from the project root using the extracted models/journeyman.step and models/elite.stl with Python 3.12, cadquery-ocp-novtk 8.0.1.1.0, trimesh 5.2.5, scipy 1.18.1 and numpy 2.5.5. Run models/step.py then models/build.py. Browser rendering uses locally vendored Three.js 0.180.0, OrbitControls and three-mesh-bvh 0.10.1. Remaining-stock CSG is FreeCAD or SolidCraft. Manifold 4.0.0 remains vendored from the previous kernel and is not the authority. See web/vendor/three.LICENSE, web/vendor/three-mesh-bvh.LICENSE and web/vendor/manifold/LICENSE.

## The drawn machine
The 3D view draws the machine from `web/machineview.mjs`: the router (`routerview.mjs`, whose rounded housing and cast head are made by `soft.mjs`), its mount and the Z slider (`headview.mjs`), feet, rails, ball screws, gantry, carriage and cable chains (`gantryview.mjs`), the QCW frame and its fixed stand (`qcwview.mjs`), and the screen and control box (`consoleview.mjs`). Shapes shared with the rotary unit are in `shapes.mjs`. `?look=classic` still shows the Elite STL.

The drawing never takes part in a check. The scan in the browser uses `elite.bin` and the boxes of `frameunit.mjs`, which are loaded but not shown; the review uses `setup-geometry.json`. Keep it so when you change the drawing.

`research/onefinity/machine-dimensions.json` is the only table of sizes, with a status and a source for each. After a change run `node scripts/machine_dims.mjs --sync`, which writes `web/machinedims.mjs`. Only `owner-measured` is measured on the machine, `unknown` is a guess that fills the picture, and none of them is a travel limit. The Elite STL has three thin X tubes; the owner's photos show two of 50 mm, as in the Journeyman STEP file, so the drawing follows the STEP file. The ball screws turn with the listed leads (X 16 mm, Y and Z 10 mm a turn).

## The router
The router is our own drawing, `routerview.mjs`, made from numbers: the lid with its air slots, slanted corners and joint, the speed dial in its hollow, switch, brush caps, corner screws, raised name, cast head, body with rack and scales, spindle lock, collet, nut and cord. Heights and shapes follow the owner's photos of 2026-12-22 with a rule in the picture (about 2 mm). A CAD model from GrabCAD was looked at beside it for parts that the photos hide and for the reach towards the cord (63 mm from the axis, which the photos confirm); no geometry was taken from it, and Millroom does not load or hold one. Where they differed the photos won: on the owner's router the cord, switch and brushes sit about 12 mm lower than in that model.

Two more models were compared, and the drawing takes nothing from them. Onefinity Elite Journeyman (https://grabcad.com/library/onefinity_elite_journeyman-step-1) has thin X tubes of 35 mm, while the owner's photos show two of 50 mm; its Y tubes agree with the drawing to 2 mm. CNCTOPBAOS K11 (https://grabcad.com/library/cnctopbaos-k11-100mm-4th-axis-assembly-v4-1) has a chuck with three jaws and no motor or tailstock; its axis height of 65 and chuck of 100 agree.
