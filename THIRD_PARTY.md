# Parts by others

Millroom itself is under the [MIT licence](LICENSE). These parts are not, and keep their own.

| Part | Licence | Where |
| --- | --- | --- |
| three.js, OrbitControls | MIT | `web/vendor/`, `three.LICENSE` |
| three-mesh-bvh | MIT | `web/vendor/`, `three-mesh-bvh.LICENSE` |
| Manifold | Apache-2.0 | `web/vendor/manifold/` |
| Svelte | MIT | Built into `web/next/` |
| Liberation fonts | SIL Open Font License 1.1 | `rust/crates/cam/fonts/`, built into the program |
| SQLite | Public domain | Built into the program |
| Rust crates | MIT, Apache-2.0, Zlib, 0BSD or Unlicense, some with Unicode-3.0 data | `rust/Cargo.lock` lists them, `RUST_LICENSES.txt` in the release file has their texts |
| Open CASCADE through `occt-wasm` | LGPL 2.1 with the OCCT exception | Only when you build `rust/cad` yourself. Not in the release files |
| Onefinity Elite test files, by OnefinityCNC | CC BY-SA, as stated where they were published | `examples/open-gcode/onefinity-elite-test/` |
| Spoilboard dog holes, by Brian Topping | Apache-2.0 | `examples/open-gcode/onefinity-spoilboard-dog/` |
| Spindle programs, by Carl Slater | GPL-2.0 | `examples/open-gcode/masso-gcode/` |
| Probing macro, by James Clough | MIT | `examples/open-gcode/masso-macros/` |
| 3D_Chips, by Rab Gordon, Gary Drew and Paul Corner | GPL, as its header says | `examples/open-gcode/linuxcnc-dialect-control/` |

The G-code samples are test files. Their sources are in `examples/open-gcode/README.md`.

Sizes and facts in `research/` come from the pages named there. The 3D machine is drawn by this project. MASSO, Onefinity and Makita are names of their owners.
