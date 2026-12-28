---
name: mill-cam
description: Post workshop mill jobs that mill-create does not cover, using FreeCAD CAM with the installed MASSO G3 post or a Fusion MASSO mill post. Use for CAM toolpaths, FreeCAD Path, Fusion posts, and any geometry beyond rectangle, pocket, circle and nested sheet drafts. mill-review every posted program.
---
Read docs/setup.md and research/cam/README.md. Keep missing setup explicit. Do not invent feeds, stepover, fixtures, travel, tool length or a MASSO post. A brief is not a posted job.

If the job is a documented rectangle, finished rectangular pocket, circular pocket or hole, or nested sheet, use mill-create.

Otherwise use suitable CAM. Prefer FreeCAD CAM on this machine when `freecadcmd` is present. Record the installed FreeCAD version. On FreeCAD 1.1.4 the MASSO post is `refactored_masso_g3`. Default output uses `T# M6`, preamble `G49`, and `G43 H#` after each tool change unless `--no-tlo` is set. Preserve the posted text. Never strip `G43`, `G49` or any other word to make mill-review pass. Classify unlisted codes with docs/gcodes.json and docs/setup.md.

For Fusion, use the official MASSO mill post named in research/cam/sources.json. Do not use the Autodesk plasma post. Historical owner Fusion settings in research/onefinity/workshop-notes.md stay provisional. Do not store the `.cps` post in this repository.

Write unmodified posted NC to a new revision. Run `scripts/millroom job-hook --nc FILE --out out/UNIQUE` so basic validation runs first, then mill-review of that exact file. Read `validation.json` and `review.json` even on exit 2. Compare the digest. Compare remaining stock with the FreeCAD or SolidCraft kernel. Require camotics-compare only as an optional XYZ check after mill-review. A CAM backplot is not machine clearance. Deliver the plan, posted NC, review and blockers together. Never transfer as part of posting. The hook cannot authorize machining.
