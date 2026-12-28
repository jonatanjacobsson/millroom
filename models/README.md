# The drawn machine

The 3D view draws the machine from code in `web/machineview.mjs`: the router (`routerview.mjs`), its mount and the Z slider (`headview.mjs`), rails, gantry and cable chains (`gantryview.mjs`), the QCW frame (`qcwview.mjs`), and the screen and control box (`consoleview.mjs`). There is no CAD file by anyone else in this project.

The drawing never takes part in a check. The scan in the browser uses `web/elite.bin`, plain boxes for the fixed rails, feet and control box, and the boxes of `frameunit.mjs`. The review uses `web/setup-geometry.json`. `web/reference.bin` holds the same boxes for the comparison in the older app.

`research/onefinity/machine-dimensions.json` is the only table of sizes, with a status and a source for each. After a change run `node scripts/machine_dims.mjs --sync`. Only `owner-measured` is measured on a machine, `unknown` is a guess that fills the picture, and none of them is a travel limit.
