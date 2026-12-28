# Open G-code samples

Local copies for exercising mill-review. None of these is a posted job for this mill. `machine.json` still has null travel, fixture, tool, clearance, feed and RPM fields. Every review stays BLOCKED. Do not transfer these files to the controller.

The private USB archive under `private/masso-20261220/` is not copied here.

Some local review copies stay off the hosted repository because their licenses do not grant redistribution. Those files remain on the workshop machine only.

## Onefinity Elite Gen 1 factory test

Source: https://www.filefinity.com/model/698f4b4a5a5a2b1724b986ec  
Forum: https://forum.onefinitycnc.com/t/elite-gen-1-test-file/18776  
License: Creative Commons Attribution-ShareAlike, as stated on the Filefinity post. Attribution: OnefinityCNC.  
The public post API served the model files. The Filefinity download button then asked for a login, so these copies came from that public model URL, matching the listed byte sizes.

| File | Dialect |
| --- | --- |
| `onefinity-elite-test/Masso_Onefinity_Elite_Gen1_MassoTest_File.nc` | MASSO. Header says Onefinity Masso Inch 202509. 0.250 in slot drill, S15000, material 11 x 4 x 0.5 in, Z zero on the material surface, XY lower left. Tool setter disabled. |
| `onefinity-elite-test/Redline_Onefinity_Elite_Gen1_MassoTest_File.nc` | Not MASSO. Filefinity says converted from the Masso file for RealTime CNC / Redline. |
| `onefinity-elite-test/Buildbotics_Onefinity_Elite_Gen1_MassoTest_File.ngc` | Not MASSO. Filefinity says converted from the Masso file for the Buildbotics controller. |

## Onefinity Foreman spoilboard dog holes

Source: https://github.com/briantopping/spoilboard-dog  
License: Apache-2.0. See `onefinity-spoilboard-dog/LICENSE.txt`.  
Hand-written for a MASSO G3 Touch on a Onefinity Foreman. Inches. Subprograms `1.nc` and `2.nc` are called from `main.nc`. Semicolon comments. R-word arcs. The author later reported a Y overtravel on the last row on their machine. That does not measure this mill.

## MASSO G3 spindle macros

Source: https://github.com/ShamanTcler/Masso-GCode  
License: GPL-2.0. See `masso-gcode/LICENSE`.  
`CNCDepot18KBreakin.nc` and `CNCDepot18KWarmUp.nc` are spindle dwell programs written for a MASSO G3. They contain no cutting motion. The 18,000 RPM spindle in the comments is not this machine's Makita router.

## Claimed MASSO probing macro

Source: https://github.com/clough42/masso-macros  
License: MIT. See `masso-macros/LICENSE`.  
`center_probe_universal.cnc` is labeled for Masso by its author. The body uses LinuxCNC-style `#` variables, `IF/THEN/ENDIF` and semicolon comments. MASSO's published G-code index does not document that macro language. Treat it as not MASSO dialect until a controller run shows otherwise.

## MASSO documentation snippets

Source pages are named in each local file under `masso-docs/`.  
License: MASSO documentation, all rights reserved. These are the published examples, not a redistribution license. They are incomplete programs. Units are not fixed unless the snippet itself says G20 or G21. The snippet files stay local and are not in the hosted repository.

## Sherline MASSO header

Source: https://sherline.com/wp-content/uploads/2019/10/masso_program_inst.pdf  
License: Sherline Products Inc., 2019-10-09. Local copy of the published header, tool-change and end example. Inches. No cutting moves between the tool changes. No redistribution license was found, so `sherline-masso/` stays local.

## Fusion MASSO post sample

Source: https://cam.autodesk.com/posts/view.php?name=masso  
License: Autodesk sample page. The page itself says blocks are skipped and the program is only for review. No redistribution grant was found for the sample G-code, so `fusion-masso-post/` stays local. The excerpt keeps those skip markers. It is not a complete program. The current post processor download is a `.cps` script, not G-code, and is not stored here.

## LinuxCNC dialect control

Source: https://github.com/LinuxCNC/linuxcnc/blob/master/nc_files/3D_Chips.ngc  
License: the file header says it is released under the GPL. The LinuxCNC tree uses GPL-2.0.  
`linuxcnc-dialect-control/3D_Chips.ngc` is not MASSO dialect. It uses named parameters, `G64` and `M2`.

## Missing on this machine

Work zero, stock, fixture, installed tool, holder sweep, G54 tool-center bounds, clearance, feeds, plunge, RPM range and homing are still unknown. A sample coordinate is not a travel limit. A clean static check would not authorize machining, and none of these checks is clean.
