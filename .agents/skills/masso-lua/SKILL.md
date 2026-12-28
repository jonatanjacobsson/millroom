---
name: masso-lua
description: Investigate myWorkshop Lua editor behavior, map MASSO .mcs events, draft or audit controller Lua for G3-Touch-12345. Use mill-review for NC motion.
---
Read docs/editor.md and machine.json first. Identify the exact trigger, execution frequency, expected state and failure behavior. Run `scripts/millroom lua-check --events` to resolve the filename. Confirm against the breadcrumb. Preserve imported originals and work on separate text .lua drafts. Never treat a renamed Lua source file as a verified MASSO export.

1. Prefer a manually invoked action button for isolated diagnostics. Keep background handlers bounded and idempotent. Inspect repeated invocation, missing files, stale job state, nil returns, units and tool selection. Flag waits, writes, file loads, motion and interlock changes. Never depend on Lua to implement a safety circuit.
2. Run `scripts/millroom lua-check examples/status.lua` with the actual path. Review every reference against the official versioned API. The lexical list includes comments and strings and misses aliases and dynamic indexing. Reject unresolved calls. Read `findings` too: v5 software from 5.13 has API 1.0, V6 has API 2.0 with other names (docs/lua-api.json). Use `--api 2.0` to see what a script needs changed for V6. A `moves` finding is a call that can start or move the machine: never draft one. `hidden` means a call that the check cannot follow. Never execute unknown Lua to discover what it does.
3. For editor comparison use the isolated procedure in docs/editor.md. Report local syntax, F8 results, API evidence, trigger, side effects, compatibility and unresolved assumptions independently. Review any referenced NC program with mill-review.
4. Save, export, installation and running are distinct actions. Preserve the user's project. Verify entitlement and firmware before proposing deployment.
