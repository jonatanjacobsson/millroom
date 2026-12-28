---
name: camotics-compare
description: Compare a mill-reviewed XYZ NC program with CAMotics as an independent three-axis stock simulator. Use after mill-review when a second stock, path or LinuxCNC-dialect check is requested. Do not treat CAMotics as MASSO authority.
---
Read research/cam/README.md. mill-review the file first. CAMotics is optional. Confirm `camotics` or `camsim` on PATH. Do not install it unless the user asks.

CAMotics reads a LinuxCNC subset, not MASSO. Record which commands it accepted, warned on, or ignored. It warns and continues on unknown codes such as `M98`. It is three-axis only. It does not replace mill-review, fixture collision, holder sweep or rotary A.

Keep GPL CAMotics outside the Millroom browser bundle. Compare extents, plunge depths and remaining material only when tools and stock are explicit. Missing setup stays BLOCKED. A matching simulation cannot authorize machining. Report mill-review status, CAMotics coverage, dialect gaps and missing inputs separately.
