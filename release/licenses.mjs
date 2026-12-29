// The licence texts of every Rust crate that is built into a program, on any system: node release/licenses.mjs PUBLIC_COPY
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
const args = ["metadata", "--format-version", "1", "--locked", "--manifest-path", join(process.argv[2], "rust/Cargo.toml")];
const all = JSON.parse(execFileSync("cargo", args, { maxBuffer: 1 << 28 }));
const used = new Set(all.resolve.nodes.map((n) => n.id));
for (const p of all.packages.filter((p) => p.source && used.has(p.id)).sort((a, b) => a.name.localeCompare(b.name))) {
  const dir = dirname(p.manifest_path);
  const texts = readdirSync(dir).filter((f) => /^(licen[sc]e|copying|unlicense|notice)/i.test(f)).sort();
  console.log(`${"=".repeat(78)}\n${p.name} ${p.version} · ${p.license} · ${p.repository ?? ""}`);
  for (const f of texts) console.log(`--- ${f}\n${readFileSync(join(dir, f), "utf8").trim()}`);
  if (!texts.length) console.log("(The package has no licence file of its own; the licence is named above.)");
}
