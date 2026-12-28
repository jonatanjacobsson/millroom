# CAM sources and skill search · 21 December 2026

No established MASSO CAM skill pack was found on GitHub, skills.sh, SkillMD, or Scholar. Millroom keeps local `mill-create`, `mill-review` and `masso-lua`. New local skills wrap the useful external sources. Nothing from the search was installed or vendored.

Keep work offline unless a transfer is requested. mill-review every posted program. A CAM preview, CAMotics view or paper metric cannot authorize machining.

## Local observation · 21 December 2026

This workshop machine now has FreeCAD 1.1.4 (`freecadcmd`) and SolidCraft 0.54.1. CAMotics, `camsim` and LinuxCNC `rs274` are not installed.

The installed FreeCAD CAM post is `refactored_masso_g3` at `/usr/lib/freecad/Mod/CAM/Path/Post/scripts/refactored_masso_g3_post.py`. It inherits the refactored LinuxCNC post and sets `TOOL_BEFORE_CHANGE` so tool changes post as `T# M6`. The FreeCAD unit test `TestRefactoredMassoG3Post` expects this default output with an empty path:

    G17 G54 G40 G49 G80 G90
    G21
    G54
    M5
    T1 M6
    G43 H1
    M05
    G17 G54 G90 G80 G40
    M2

`--no-tlo` suppresses `G43`. The preamble still contains `G49` unless the preamble is changed. Local mill-review records `G43` and `G49` as unlisted in the MASSO G-code snapshot. Do not strip those words to make a review pass. Current FreeCAD `main` marks a later `masso_g3_post.py` deprecated in favor of machine-based posting; that migration was unfinished in the August 2026 tracking discussion. Pin the installed 1.1.4 post until a local sample documents a later revision.

## Ranked finds

| Rank | Name | Kind | License | MASSO | Adopt? |
| --- | --- | --- | --- | --- | --- |
| 1 | FreeCAD CAM + `refactored_masso_g3` | CAM app / post | LGPL-2.1+ | Yes, after mill-review | Yes. Use `mill-cam`. |
| 2 | Fusion MASSO mill post | Official post | Autodesk proprietary | Yes | Yes, when Fusion is the CAM. mill-review posted NC. Do not store the `.cps` here. |
| 3 | CAMotics | 3-axis simulator | GPL-2.0+ | Partial XYZ subset | Yes as optional comparator. Use `camotics-compare`. Not installed. |
| 4 | LinuxCNC `rs274` and G-code overview | Interpreter / docs | GPL-2.0 | Dialect test design only | Guidance only. MASSO remains the dialect authority. |
| 5 | OpenCAMLib | 3D toolpath library | LGPL-2.1 | No MASSO post | Later, after a verified post. |
| 6 | MillBill | Paper + research code | Paper CC BY 4.0; code MIT | No | Read for architecture: plan, then simulate posted NC. |
| 7 | CLI-Anything FreeCAD skill | Skill pack | Apache-2.0 | Indirect | Do not install. Thin CAM coverage. |
| 8 | freecad-mcp | MCP | LGPL-2.1 | Indirect | Do not install. CAM needs a weekly FreeCAD. |
| 9 | VNCK NC validation paper | Paper | Paper | Method only | Read: controller-kernel checks catch syntax that 3D stock sim misses. |
| 10 | OpenAI `prepare-fusion-manufacturing` | Skill pack | Apache-2.0 | Only with Fusion + MASSO post | Do not install. Useful pattern: missing setup stays explicit. |

## Skip

- skills.sh CAM skills from `chimeranext/better-toolkits`, `ffsshhttiikk/opencode-agents-skills` and `bytesagain/ai-skills`: documentation-only, few installs, no MASSO dialect.
- `earthtojake/text-to-cad` `gcode` skill: FDM slicing.
- `a5c-ai/babysitter` CNC skill and `wonsukchoi/domain-experts` CNC programmer: generic judgment text.
- `zeropartcad/cad-agent-skills`: created 20 December 2026, no established use.
- `jokerjokerx/cnc-gate`, `v0l/cambench`, `billschaller/ClauderaCAM`: new or machine-specific.
- `AgentCADCAM`: roadmap only.
- PyCAM: last push January 2024.

## Dialect notes for comparators

CAMotics reads a LinuxCNC subset. It warns on unknown codes such as `M98` and continues. It is three-axis only. It does not detect holder or fixture collisions. Keep GPL CAMotics outside the Millroom browser bundle.

LinuxCNC modal groups and `rs274` help design mill-review tests. LinuxCNC `#` macros, `G64` and named parameters are not MASSO.

Fusion MASSO mill post is the official mill post. MASSO documents that the Autodesk plasma post does not work correctly with MASSO.

## Local skills

- `mill-cam` posts geometry that mill-create does not cover, then mill-reviews the exact text.
- `camotics-compare` runs an optional independent XYZ stock check after mill-review.

See [sources.json](sources.json).
