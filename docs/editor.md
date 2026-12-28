# MASSO Lua editor observations
Observed 2026-12-20 in the signed-in myWorkshop project Testing. No project save, export, import or controller execution was requested during the tests. The browser console was available. REA was unavailable in this session, so these are UI and console observations. No private endpoints or controller internals were inspected.

## Project and event model
The new-project dialog exposes name, serial range endpoints, password and description. Only the name visibly carried a required marker. The editor has Save Project, Export Event(s) and Import Event(s). Export opens a selection dialog with Event, Lock and Serial columns, Cancel and Export. We cancelled. The meaning of locks, persistence across reloads, autosave, output encoding, import merging and deployment remain unverified.

The Testing tree exposed 18 headings. Clicking Custom M Codes added no event button. The export list and expanded tree agreed on 29 selectable events. IO, Spindle, Dust Hood, Coolant, Tool Setter, Auto Tool Zero, Probe, Alarms, USB, QR Scanner and Custom M Codes had no corresponding export rows in this project. Recheck after changes to software or permissions.

The UI ID btn_event_N and three-digit filename prefix are separate. All 29 breadcrumbs were read individually. See [events.json](events.json) for exact names. System uses 000/001, Homing 012–014, E-Stop 018/019, Door 020/021, Tool Change 040/041/044, Graphical Interface buttons 1–16 use 077–092, Job end uses 114. Do not derive a filename by subtracting one from N.

## Validation experiment
Event changes and edits produced this repeated console message.

    [EditorManager] validateLua shouldValidate=true expectedLang=lua modelLang=lua

This records validation selection. The actionable errors appeared in the editor through F8. On Action Button 16 the first line produced these results.

- `local x = )` produced `[1:10] <expression> expected near ')'`. The UI pointed to 1:11.
- `G21 G90` produced `[1:4] '=' expected near 'G90'`. The UI pointed to 1:5.
- `local x = M.fake.missing()` produced no F8 problem.
- `local x = "G999 X100000"` produced no F8 problem.

Both errors showed a one-column display difference. Preserve both fields. The latter probes establish a blind spot for these examples. No evidence here establishes NC parsing, simulation, travel checks or actual runtime support. Local luac 5.5.1 agreed on all four syntax outcomes. It is an independent parser with potentially different language support.

## Repeating the experiment
Use an authorized scratch project and a known blank event. Record the breadcrumb, exact initial text and line count before editing. Wait for the text to settle after switching. A whole-buffer paste briefly appeared and reverted twice during this session. Typing on line one persisted long enough to inspect. Verify the input immediately before reading F8. Escape closes the diagnostic. Capture only editor-specific log entries, input and displayed locations. Restore original text and verify again. The tested buffer ended at six empty lines. Server persistence was not checked.

Typing M. and requesting suggestions exposed version fields under M.api.version (major, minor, patch, string), M.axis.get_machine_position, M.file.load_gcode_file, M.file.loaded_gcode_file and M.gui entries for action_button_color, action_button_hide, action_button_show, action_button_text, action_button_text_color and action_window_hide. This is a partial completion sample. Confirm signatures independently.

## Vendor references
[MASSO Lua functions](https://docs.masso.com.au/lua-functions) specifies Professional, software 5.13 and API 1.0.0 as the documented baseline. The dashboard said Advanced. Editor access alone proves no controller entitlement. [File API](https://docs.masso.com.au/custom-scripts-M.file) distinguishes querying the loaded path from loading a file by name and checking a boolean result. Neither result certifies a toolpath. Use [supported G-codes](https://docs.masso.com.au/supported-g-codes) and the installed firmware documentation for NC semantics.

## Local Lua job test · 2026-12-20

Testing → Graphical Interface → Action Button 16. The console reported “Using luaVersion 1.0.0”. Treat that as the editor label, not a Lua interpreter version. A full-buffer paste reverted. After typing a comment and inserting the generator before the original blank lines, a readback matched the complete test string. F8 showed no diagnostic. The five original newline characters were restored and compared exactly. No Save, Export or execution on the controller.

The editor test used lua/rectangle.lua through the local preview assignment, excluding the final return added for the desktop adapter. It constructs text only. [MASSO standard libraries](https://docs.masso.com.au/custom-scripts-Lua-Standard-Libraries) list string formatting, math and table operations. The local adapter uses desktop-only file and output facilities. It does not imply the controller can write jobs or that our controller has the scripting entitlement.

Select Lua in Millroom’s Program source, review and open 3D machine. Agents can add "generator":"lua" to examples/setup.json in memory and submit it to /api/review. Only the bundled template runs via lua5.4 -E. Pass numeric parameters only. The checker compares the parsed trace and findings with the Python generator and rejects disagreement. Both share the same limited parser. No raw Lua execution endpoint exists.

The MCP tools `draft_lua_app`, `lua_check` and `lua_events` write Lua drafts under out/harness and run `scripts/millroom lua-check` on the text. Action-button drafts stay uninstalled. Review any referenced NC with mill-review.

V6 has Lua API 2.0, where many functions have other names. [lua-api.json](lua-api.json) has the names of both versions from the vendor's pages of 2026-12-21. `lua-check FILE --api 2.0` lists each call that was renamed, that the V6 beta does not have, that gives another answer, or that can move the machine. Without `--api` the software in machine.json decides. A clean list is no proof that a script works: nothing was run on a controller.
