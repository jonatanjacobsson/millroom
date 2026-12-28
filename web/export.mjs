// NC copy download, Prepare reasons and grouped findings. No DOM except saveText.

// Reasons the reviewed USB handoff cannot run. Mirrors rust/crates/server/src/handoff.rs;
// the server stays the authority.
export function prepareBlockers(result, { archive = false } = {}) {
  if (!result) return ["No review yet. Review the job first."];
  const { job, report } = result;
  const out = [];
  if (archive) out.push("Archive original. Preparation covers generated drafts only.");
  if (job.synthetic) out.push("Synthetic example values. Synthetic jobs stay offline.");
  else if (
    /\b(demo|example|synthetic)\b/i.test(
      [job.brief, job.material, job.tool?.name].join(" "),
    )
  )
    out.push("Brief, material or tool name says demo, example or synthetic.");
  if (job.source) out.push("Existing or imported G-code. Preparation covers generated drafts only.");
  if (job.generator) out.push("Lua draft. Preparation covers the Python drafts only.");
  const other = (job.operations ?? (job.shape ? [job.shape] : []))
    .map((op) => op.kind || "rectangle")
    .filter((kind) => !["rectangle", "pocket", "circle"].includes(kind));
  if (other.length)
    out.push(
      "Kind “" + [...new Set(other)].join(", ") + "”. Preparation covers rectangle, pocket and circle.",
    );
  if (report.status !== "MANUAL REVIEW") {
    const errors = report.errors || [],
      missing = report.missing || [];
    out.push(
      "Review is " +
        report.status +
        (errors.length ? " · " + errors.length + (errors.length === 1 ? " finding" : " findings") : "") +
        (missing.length ? " · missing " + missing.join(", ") : ""),
    );
  }
  return out;
}

export async function sha256Hex(text) {
  if (!globalThis.crypto?.subtle) return null;
  const bytes = await globalThis.crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode(text),
  );
  return Array.from(new Uint8Array(bytes), (v) => v.toString(16).padStart(2, "0")).join("");
}

// Refuse to save text that differs from what was reviewed or hashed.
export async function checkExport(file, reviewedSha) {
  if (!file || typeof file.nc !== "string" || !file.filename || !file.sha256)
    throw Error("Export reply is incomplete. Nothing saved.");
  if (reviewedSha && file.sha256 !== reviewedSha)
    throw Error("Export digest differs from the reviewed program. Nothing saved. Review again.");
  const local = await sha256Hex(file.nc);
  if (local && local !== file.sha256)
    throw Error("Downloaded text does not match its SHA-256. Nothing saved.");
  return { verified: Boolean(local) };
}

export function saveText(doc, filename, text) {
  const url = URL.createObjectURL(
    new Blob([text], { type: "application/octet-stream" }),
  );
  const link = doc.createElement("a");
  link.href = url;
  link.download = filename.replace(/[^\w.-]+/g, "_");
  link.hidden = true;
  doc.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}

const lineList = (lines) =>
  lines.length
    ? " · " +
      (lines.length === 1 ? "line " : "lines ") +
      lines.slice(0, 6).join(", ") +
      (lines.length > 6 ? ", …" : "")
    : "";

// Returns display strings for grouped findings, or null when the API sends none.
export function groupedFindings(result) {
  const report = result?.report;
  const groups = [
    report?.grouped,
    report?.groups,
    report?.grouped_findings,
    report?.findings,
    result?.grouped,
    result?.groups,
  ].find(
    (g) => Array.isArray(g) && g.length && g.every((x) => x && typeof x === "object"),
  );
  if (!groups) return null;
  const out = [];
  for (const g of groups) {
    const message = g.message || g.finding || g.title || g.text || g.code;
    if (!message) return null;
    // Workshop sends lines as text such as "L10-13, L41".
    const lines = Array.isArray(g.lines) ? g.lines : g.first_line != null ? [g.first_line] : [];
    const count = g.count ?? (lines.length || 1);
    out.push(
      message +
        (count > 1 ? " × " + count : "") +
        (typeof g.lines === "string" && g.lines ? " · " + g.lines : lineList(lines)),
    );
  }
  return out;
}
