# myWorkshop Lua editor assets · 2026-12-20

The browser exported [monaco.css](monaco.css) from [myWorkshop](https://myworkshop.masso.com.au/application/common/monaco/assets/css/monaco.css). Both observed slash variants had SHA-256 de759882459a1f6c7eac5ab5ec06540a0defeb79318b7293992d6ebfe8aeb56b. This is the app's helper stylesheet for editor layout, active event state, errors and forms. Keep as reference. No redistribution license was established. Our renderer does not import it.

## Observed script names

The browser listed these filenames and did not support exporting script bodies. Groupings below are based on names. Loading order, call relationships and actual implementation remain unverified.

- UI dependencies — jquery-3.7.0.min.js, toastr.min.js, popper.min.js, bootstrap.min.js
- General app — custom.js, Toast.js, Config.js, Validator.js, UIConfig.js, main.js
- Editing — MonacoLoader.js, EditorStateManager.js, EditorInstance.js, EditorHelpers.js, EditorManager.js, EditorUI.js
- Event and file handling — EventsManager.js, McsFileHandling.js, jszip.min.js
- Lua — lua.vm.js, luaparse.js, lua.js
- Monaco — loader.js, editor.main.js, editor.main.nls.js

No filename identified a dedicated toolpath renderer. This inventory covers the Testing editor only. See [runtime probes](../../docs/editor.md). The editor name EditorManager matches the observed console tag. The presence of lua.vm.js alone does not demonstrate execution.

## Local visualization

[toolpath.mjs](../../web/toolpath.mjs) is original project code. Load review.json from the offline checker and use segments(report) for XYZ or project(report, plane) for XY, XZ or YZ. Every segment links back to a source line. Preserve report status and errors alongside any view. Missing starting coordinates create breaks. Depth-only moves become points in XY. An unsupported block can truncate the path. Do not infer safety from the preview.

Run node --test tests/toolpath.test.mjs from the project root.

## V6 and MASSO Link 3

[v6-support.md](v6-support.md) says what V6 gives the app and the MCP server, what is built, and what is unknown until V6 is on the machine.
