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
| Rust crates | MIT, Apache-2.0, ISC, BSD-3-Clause, Zlib, 0BSD or Unlicense, some with Unicode-3.0 data, and the root certificates of Mozilla under CDLA-Permissive-2.0 | `rust/Cargo.lock` lists them, `RUST_LICENSES.txt` in the release file has their texts |
| WebView2 loader, by Microsoft | BSD-3-Clause, text below | `WebView2Loader.dll`, packed into the Windows program |
| Open CASCADE through `occt-wasm` | LGPL 2.1 with the OCCT exception | Only when you build `rust/cad` yourself. Not in the release files |
| MASSO Link 3, by Hind Technology Australia (MASSO) | [MASSO's terms](https://www.masso.com.au/terms-and-conditions/), which do not allow passing it on | **Not in this repository, the release files or the container.** Millroom fetches it from www.masso.com.au when you press the button |
| Onefinity Journeyman model, by Anon E. Moose | [GrabCAD](https://grabcad.com/library/onefinity-journeyman-1), non-commercial use with the maker named. Its own text: "free to used and share" | `models/journeyman.step`, `models/reference.stl`, `web/reference.bin` |
| Onefinity Elite Journeyman model, by michael lawrence after Anon E. Moose | [GrabCAD](https://grabcad.com/library/onefinity_elite_journeyman-1), non-commercial use with the maker named | `models/elite.stl`, `web/elite.bin` |
| CNCTOPBAOS K11 rotary unit model, by Cody Bergeron | [GrabCAD](https://grabcad.com/library/cnctopbaos-k11-100mm-4th-axis-assembly-v4-1), non-commercial use with the maker named | `models/k11-rotary.step`. Not in the release files |
| Onefinity logo, traced for the example in the app and the clips | Belongs to Onefinity. Not under the MIT licence, and Onefinity has not made or approved Millroom | `demo/release/onefinity-logo.txt`, `demo/jobs/logo.json`, `demo/jobs/sign-1.json` to `sign-3.json`, built into the program |
| Onefinity Elite test files, by OnefinityCNC | CC BY-SA, as stated where they were published | `examples/open-gcode/onefinity-elite-test/` |
| Spoilboard dog holes, by Brian Topping | Apache-2.0 | `examples/open-gcode/onefinity-spoilboard-dog/` |
| Spindle programs, by Carl Slater | GPL-2.0 | `examples/open-gcode/masso-gcode/` |
| Probing macro, by James Clough | MIT | `examples/open-gcode/masso-macros/` |
| 3D_Chips, by Rab Gordon, Gary Drew and Paul Corner | GPL, as its header says | `examples/open-gcode/linuxcnc-dialect-control/` |

The G-code samples are test files. Their sources are in `examples/open-gcode/README.md`.

Sizes and facts in `research/` come from the pages named there. The 3D machine, its Makita router and the rotary unit are drawn by this project. `web/elite.bin` and `web/reference.bin` are in the release files too, for the collision scan. To sell Millroom, ask the makers of those models first or leave them out. MASSO, Onefinity and Makita are names of their owners.

## WebView2 loader

Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
* Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.
* The name of Microsoft Corporation, or the names of its contributors may not be used to endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
