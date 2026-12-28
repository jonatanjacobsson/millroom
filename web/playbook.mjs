import { loadEvidence, recorded, saveEvidence } from "./evidence.mjs";

const el = (id) => document.getElementById(id);

function append(parent, tag, text) {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  parent.append(node);
  return node;
}

function addFact(list, item) {
  const row = append(list, "div", "");
  row.className =
    "playbookFact" + (item.missing || item.incomplete ? " missing" : "");
  append(row, "span", item.label);
  append(row, "b", item.missing ? "Missing" : item.value);
}

function addCheck(card, action, detail, checks, evidence) {
  const item = append(card, "div", "");
  item.className = "guideItem";
  const label = append(item, "label", "");
  const box = append(label, "input", "");
  box.type = "checkbox";
  checks.push(box);
  const text = append(label, "span", "");
  append(text, "strong", action);
  const field = append(item, "label", "Recorded value");
  field.className = "guideEvidence";
  const input = append(field, "input", "");
  input.type = "text";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.placeholder = "Missing";
  input.setAttribute("aria-label", "Recorded value for " + action);
  input.dataset.evidenceKey = evidence.key;
  input.value = recorded(evidence.values, evidence.key);
  input.addEventListener("input", () => {
    saveEvidence("f8", evidence.key, input.value, evidence.values);
  });
  if (detail) {
    const more = append(item, "details", "");
    more.className = "guideWhy";
    append(more, "summary", "Details");
    append(more, "p", detail);
  }
}

export async function renderPlaybook(book) {
  const root = el("playbookCards");
  if (!root) return;
  root.replaceChildren();
  el("playbookTitle").textContent = book.title || "Job playbook";
  el("playbookExample").hidden = !book.example;
  el("playbookStatus").textContent =
    (book.status || "BLOCKED") +
    " · digest " +
    (book.sha256 || "Missing") +
    " · cannot authorize machining";
  el("playbookIntro").textContent = book.disclaimer || "";
  const evidenceValues = await loadEvidence("f8");
  const digest = book.sha256 || "Missing";
  const checks = [];
  for (const section of book.sections || []) {
    const card = append(root, "details", "");
    card.open = true;
    const summary = append(card, "summary", section.title + " ");
    const counter = append(summary, "span", "");
    if (section.facts) {
      const list = append(card, "div", "");
      list.className = "playbookFacts";
      for (const item of section.facts) addFact(list, item);
      counter.textContent = section.facts.length + " fields";
    }
    if (section.checks) {
      section.checks.forEach((item, index) =>
        addCheck(card, item.action, item.detail, checks, {
          key: digest + " · " + section.id + " · " + index + " · " + item.action,
          values: evidenceValues,
        }),
      );
      const update = () =>
        (counter.textContent =
          card.querySelectorAll("input[type=checkbox]:checked").length +
          " / " +
          section.checks.length);
      card.onchange = update;
      update();
    }
  }
  if (book.sources?.length) {
    const footer = append(root, "footer", "");
    footer.className = "playbookSources";
    for (const ref of book.sources) {
      const link = append(footer, "a", ref.kind + " · " + ref.label);
      link.href = ref.url;
      link.target = "_blank";
      link.rel = "noopener noreferrer";
      if (["Owner", "Forum"].includes(ref.kind)) link.className = "owner";
    }
  }
  el("playbookCount").textContent =
    checks.length + " job checks · F7 remains the general field guide";
}

// No reviewed job means no sheet. A sample here could be mistaken for the user's part.
export function renderUnreviewed(name) {
  const root = el("playbookCards");
  if (!root) return;
  root.replaceChildren();
  root.dataset.ready = "unreviewed";
  el("playbookExample").hidden = true;
  el("playbookTitle").textContent = name || "Untitled part";
  el("playbookStatus").textContent = "Review required · no playbook for this draft yet";
  el("playbookIntro").textContent =
    "This draft has not been reviewed. Review it on F2, then open F8 again.";
  el("playbookCount").textContent = "";
}

export async function mountPlaybook(load) {
  const root = el("playbookCards");
  if (!root) return;
  root.dataset.ready = "loading";
  try {
    const book = await load();
    await renderPlaybook(book);
    root.dataset.ready = "1";
    return book;
  } catch (e) {
    root.dataset.ready = "";
    root.replaceChildren();
    el("playbookExample").hidden = true;
    el("playbookTitle").textContent = el("playbookStatus").textContent = "";
    el("playbookCount").textContent = "";
    el("playbookIntro").textContent = "Playbook unavailable · " + e.message;
    throw e;
  }
}
