// What the person takes back to the agent that made the job: their own words, the setup and every finding in the
// exact words of the check, so the agent can correct the program and publish it again.
const cutter = ({ n, tool }) => (n ? "T" + n + ": " : "") + (tool ? [tool.name, tool.diameter && "Ø" + tool.diameter + " mm", tool.flute && "cutting edge " + tool.flute + " mm", tool.stickout && "sticks out " + tool.stickout + " mm"].filter(Boolean).join(", ") : "sizes not known");
const first = (text) => Number(String(text).match(/L?(\d+)/)?.[1]) || 0;

export function messageFor({ title, job, report, cutters = [], fix = [], groups = [], lines = [], said = "", line = 0, unfinished = false }) {
  const code = (n) => (lines[n - 1] ? "\n  L" + n + ": " + lines[n - 1].trim() : "");
  const found = [
    ...groups.map((g) => "- " + g.title + " · " + g.ranges + (g.fix ? " · " + g.fix : "") + code(first(g.ranges))),
    ...fix.map((f) => "- " + f.exact + (f.lines ? " · " + f.lines : "") + code(f.line)),
  ];
  return [
    `About the Millroom job "${title}" (${report.status}).`,
    said.trim() && "What I want: " + said.trim(),
    line && "I am looking at line " + line + "." + code(line),
    "Setup:\n" + ["- Board " + JSON.stringify(job.stock) + " mm [x0, y0, z0, x1, y1, z1], " + job.material, ...cutters.map((c) => "- Cutter " + cutter(c))].join("\n"),
    unfinished && "The collision check did not finish, so there can be more.",
    found.length ? "Findings of the check:\n" + found.join("\n") : !unfinished && "The check found nothing to fix in the program. That is not an approval.",
    job.tools && "Keep every cutter in job.tools, by its number in the program: " + JSON.stringify(job.tools),
    "Correct the job and publish it to Millroom again. Do not change the board, the cutters, clamps or sizes I have given: ask me first. Tell me what you changed.",
    "Program SHA-256: " + report.sha256,
  ].filter(Boolean).join("\n\n");
}
