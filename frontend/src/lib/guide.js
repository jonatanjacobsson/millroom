// research/onefinity/guide.md: an intro, then "## group | title", "Sources: a b", text and "- [ ] action"
// lines with indented details.
export function parseGuide(text, sources) {
  const [intro, ...sections] = text.trim().split("\n## ");
  return {
    intro: intro.split("\n")[1],
    cards: sections.map((section) => {
      const [head, refs, ...body] = section.trim().split("\n"), [group, title] = head.split(" | ");
      const rows = [];
      let check = null;
      for (const line of body) {
        if (line.startsWith("- [ ] ")) {
          const action = line.slice(6).trim();
          rows.push((check = { id: title + " · " + action, action, detail: "" }));
        } else if (check && /^\s+\S/.test(line)) check.detail += (check.detail && " ") + line.trim();
        else {
          check = null;
          if (line.trim()) rows.push({ text: line });
        }
      }
      const links = refs.slice(9).split(" ").map((key) => sources[key]);
      const words = [group, title, ...rows.map((r) => r.text ?? r.action + " " + r.detail), ...links.map((r) => r.kind + " " + r.label)].join(" ").toLowerCase();
      return { group, title, rows, links, words };
    }),
  };
}
