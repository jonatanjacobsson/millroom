// Jobs that belong together: 088-01-name, 088-02-name. Earlier steps count as already cut.
const two = (n) => String(n).padStart(2, "0"), three = (n) => String(n).padStart(3, "0");
export const stem = (file) => String(file || "").replace(/\.nc$/i, "");
export const TURNED = { x: "Board turned over, front edge to the back", y: "Board turned over, left edge to the right" };

// The steps of the open job in order, with what each one is right now.
export function stepsOf(rows, series) {
  const steps = rows.find((r) => r.number === series?.number)?.steps ?? [];
  return steps.map((s) => ({ ...s, state: s.step < series.step ? "cut" : s.step === series.step ? "now" : "next" }));
}

// The box of a bar only says how far out its corners go: a square one is told by its own sides.
const size = (stock, section) => (stock && section?.width ? `${+(stock[3] - stock[0]).toFixed(1)} × ${section.width} × ${section.height} mm` : stock ? [0, 1, 2].map((i) => +(stock[i + 3] - stock[i]).toFixed(1)).join(" × ") + " mm" : "");
// The words every step of a board begins with say nothing about the step.
function shared(names) {
  const words = names.map((n) => n.split(" ")), out = [];
  while (names.length > 1 && words.every((w) => w.length > out.length + 1 && w[out.length] === words[0][out.length])) out.push(words[0][out.length]);
  return out.join(" ");
}
const capital = (text) => text.slice(0, 1).toUpperCase() + text.slice(1);

// The boards by what they belong to, newest project first, its boards in number order.
export function projectsOf(rows) {
  const found = new Map();
  for (const r of [...rows].sort((a, b) => b.number - a.number)) {
    const names = r.steps.map((s) => s.name || stem(s.file).replace(/^\d+-\d+-/, "").replaceAll("-", " "));
    const common = shared(names), id = r.project ? "project/" + r.project : "board/" + r.number;
    if (!found.has(id)) found.set(id, { id, name: r.project || capital(common || names[0]), boards: [] });
    found.get(id).boards.unshift({
      number: r.number, name: r.board || "", picture: r.picture ? `/api/series/${r.number}/${r.picture}` : "", size: size(r.steps[0].stock, r.steps[0].section),
      steps: r.steps.map((s, i) => ({ ...s, short: capital(names[i].slice(common.length).trim()) })),
    });
  }
  for (const p of found.values()) p.picture = p.boards.find((b) => b.picture)?.picture ?? "";
  return [...found.values()];
}

export function mountSeries({ api, open, current, form, notice }) {
  const $ = (id) => document.getElementById(id);
  let rows = [];
  const make = (tag, text, props = {}) => Object.assign(document.createElement(tag), { textContent: text, ...props });
  async function pick(number, step) {
    try {
      await open(await api("series/" + number + "/" + step));
    } catch (e) {
      notice(e.message);
    }
  }
  function list() {
    $("seriesList").replaceChildren(
      ...(rows.length ? rows : []).flatMap((r) => [
        make("h4", [three(r.number), r.project, r.board].filter(Boolean).join(" · ")),
        ...r.steps.flatMap((s) => [
          ...(s.turned ? [make("small", "↻ " + TURNED[s.turned])] : []),
          make("button", stem(s.file) + " · " + s.tool, { type: "button", onclick: () => pick(r.number, s.step) }),
        ]),
      ]),
    );
    if (!rows.length) $("seriesList").append(make("p", "No series yet. Give a program a job number under F5 and save it there."));
  }
  function strip() {
    const s = current()?.report?.series, steps = stepsOf(rows, s);
    $("seriesBox").hidden = !s;
    if (!s) return;
    $("seriesBox").replaceChildren(
      make("b", three(s.number)),
      ...(steps.length ? steps : [{ ...s, state: "now" }]).flatMap((q) => [
        ...(q.turned ? [make("span", "↻", { title: TURNED[q.turned], ariaLabel: TURNED[q.turned] })] : []),
        Object.assign(
          make("button", (q.state === "cut" ? "✓ " : "") + two(q.step) + " " + stem(q.file).replace(/^\d+-\d+-/, ""), {
            type: "button", title: q.state === "cut" ? "Taken as already cut" : "", onclick: () => q.state !== "now" && pick(s.number, q.step),
          }),
          q.state === "now" ? { ariaCurrent: "step" } : {},
        ),
      ]),
    );
    for (const [k, b] of [...$("seriesBox").querySelectorAll("button")].entries()) b.dataset.state = steps[k]?.state ?? "now";
  }
  async function refresh() {
    try {
      rows = (await api("series")).series;
      list();
      strip();
    } catch (e) {
      $("seriesList").textContent = e.message;
    }
  }
  $("seriesSave").onclick = async () => {
    try {
      const { job, number, step } = form.read();
      const send = (replace) => api("series", { job, number, step, name: $("seriesName").value.trim() || null, turned: $("turned").value || null, replace });
      let saved;
      try {
        saved = await send(false);
      } catch (e) {
        if (!/already has a step/.test(e.message) || !confirm(e.message + "\n\nReplace it?")) throw e;
        saved = await send(true);
      }
      form.write(saved.series);
      notice("Saved as " + saved.file);
      await refresh();
    } catch (e) {
      notice(e.message);
    }
  };
  return { refresh, strip };
}
