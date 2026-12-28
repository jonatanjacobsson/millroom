import { loadEvidence, recorded, saveEvidence } from "./evidence.mjs";

const el = (id) => document.getElementById(id);
const OBS_KEY = "millroom.controllerObservation";
const LEVELS = ["", "Core", "Advanced", "Professional"];
const LUA = [
  ["", "Unverified"],
  ["not-shown", "Custom Scripts not shown"],
  ["scripts-visible", "Custom Scripts visible"],
  ["professional-513", "Professional and software 5.13 or later"],
];

function append(parent, tag, text) {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  parent.append(node);
  return node;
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
    saveEvidence("f7", evidence.key, input.value, evidence.values);
  });
  if (detail) {
    const more = append(item, "details", "");
    more.className = "guideWhy";
    append(more, "summary", "Details");
    append(more, "p", detail);
  }
}

function clip(value, max = 80) {
  return String(value ?? "")
    .replace(/[\u0000-\u001f\u007f]/g, "")
    .trim()
    .slice(0, max);
}

function emptyObservation() {
  return {
    serial: "",
    firmware: "",
    software_level: "",
    lua_entitlement: "",
    recorded_at: "",
  };
}

function readObservation() {
  try {
    const raw = JSON.parse(localStorage.getItem(OBS_KEY) || "null");
    if (!raw || typeof raw !== "object") return emptyObservation();
    return {
      serial: clip(raw.serial),
      firmware: clip(raw.firmware),
      software_level: LEVELS.includes(raw.software_level)
        ? raw.software_level
        : "",
      lua_entitlement: LUA.some(([value]) => value === raw.lua_entitlement)
        ? raw.lua_entitlement
        : "",
      recorded_at: clip(raw.recorded_at, 40),
    };
  } catch {
    return emptyObservation();
  }
}

function writeObservation(data) {
  try {
    localStorage.setItem(OBS_KEY, JSON.stringify(data));
    return true;
  } catch {
    return false;
  }
}

function field(parent, id, labelText, control) {
  const label = append(parent, "label", labelText);
  control.id = id;
  label.append(control);
  return control;
}

function shown(value) {
  return value == null || value === "" ? "Unverified" : String(value);
}

async function readJson(path) {
  const response = await fetch(path);
  if (!response.ok) throw Error(path + " unavailable");
  return response.json();
}

function mountIdentityRecord(card) {
  const box = append(card, "div", "");
  box.className = "guideRecord";
  box.id = "identityRecord";
  append(box, "h3", "Record observed values");
  append(
    box,
    "p",
    "Type what you see on F6 and the MASSO About screen. Notes stay in this browser. They do not update F1 or machine.json. Saving never clears a machine blocker.",
  );
  const compare = append(box, "p", "Loading F1 profile and F6 live values…");
  compare.id = "identityCompare";
  const serial = field(box, "identitySerial", "Observed serial", append(box, "input", ""));
  serial.autocomplete = "off";
  serial.spellcheck = false;
  serial.placeholder = "As shown on F6 or About";
  const firmware = field(
    box,
    "identityFirmware",
    "Observed firmware",
    append(box, "input", ""),
  );
  firmware.autocomplete = "off";
  firmware.spellcheck = false;
  firmware.placeholder = "As shown on F6 or About";
  const level = field(
    box,
    "identityLevel",
    "Software level",
    append(box, "select", ""),
  );
  for (const value of LEVELS)
    level.add(new Option(value || "Unverified", value));
  const lua = field(
    box,
    "identityLua",
    "Lua entitlement",
    append(box, "select", ""),
  );
  for (const [value, label] of LUA) lua.add(new Option(label, value));
  const actions = append(box, "div", "");
  actions.className = "row";
  const save = append(actions, "button", "Save observation");
  save.type = "button";
  save.id = "identitySave";
  const copy = append(actions, "button", "Copy live F6 serial and firmware");
  copy.type = "button";
  copy.id = "identityCopyLive";
  const clear = append(actions, "button", "Clear notes");
  clear.type = "button";
  clear.id = "identityClear";
  const status = append(box, "p", "");
  status.id = "identityStatus";

  const fill = (data) => {
    serial.value = data.serial;
    firmware.value = data.firmware;
    level.value = data.software_level;
    lua.value = data.lua_entitlement;
  };
  const collect = () => ({
    serial: clip(serial.value),
    firmware: clip(firmware.value),
    software_level: LEVELS.includes(level.value) ? level.value : "",
    lua_entitlement: LUA.some(([value]) => value === lua.value) ? lua.value : "",
    recorded_at: new Date().toISOString(),
  });
  const showStatus = (data, prefix) => {
    status.textContent = data.recorded_at
      ? prefix + " · " + data.recorded_at.replace("T", " ").replace(/\.\d+Z$/, " UTC")
      : "No observation saved in this browser yet.";
  };
  const persist = (prefix) => {
    const data = collect();
    const saved = writeObservation(data);
    fill(data);
    if (saved) showStatus(data, prefix);
    else
      status.textContent =
        "Could not save in this browser. The typed values stay on screen only.";
  };

  fill(readObservation());
  showStatus(readObservation(), "Saved in this browser");
  box.addEventListener("input", () => persist("Saved in this browser"));
  box.addEventListener("change", () => persist("Saved in this browser"));
  save.onclick = () => persist("Saved in this browser");
  clear.onclick = () => {
    try {
      localStorage.removeItem(OBS_KEY);
    } catch {
      /* Keep the form usable if storage is blocked. */
    }
    fill(emptyObservation());
    showStatus(emptyObservation(), "");
  };
  copy.onclick = async () => {
    try {
      const session = await readJson("/api/controller");
      if (!session.connected) {
        status.textContent =
          "F6 is disconnected. Connect on F6, or type the About screen values.";
        return;
      }
      if (session.serial) serial.value = clip(session.serial);
      if (session.firmware)
        firmware.value = clip(String(session.firmware).replace(/^@/, ""));
      persist("Copied live F6 values");
    } catch (e) {
      status.textContent = "Live F6 values unavailable · " + e.message;
    }
  };

  Promise.all([
    readJson("/api/profile").catch(() => null),
    readJson("/api/controller").catch(() => null),
  ]).then(([profile, session]) => {
    const recorded = profile
      ? "F1 recorded · " +
        shown(profile.controller) +
        " · " +
        shown(profile.dashboard_level) +
        " · " +
        shown(profile.firmware) +
        " · Lua " +
        shown(profile.lua_enabled)
      : "F1 recorded profile unavailable";
    const live = session?.connected
      ? "F6 live · " +
        shown(session.serial) +
        " · " +
        shown(session.firmware)
      : "F6 live · disconnected";
    compare.textContent = recorded + ". " + live + ".";
  });
  return box;
}

export async function mountGuide() {
  const cardsRoot = el("guideCards");
  if (!cardsRoot || cardsRoot.dataset.ready) return;
  cardsRoot.dataset.ready = "loading";
  try {
    const [guide, sources, evidenceValues] = await Promise.all([
      fetch("/guide.md").then((r) => r.text()),
      fetch("/sources.json").then((r) => r.json()),
      loadEvidence("f7"),
    ]);
    const [intro, ...sections] = guide.trim().split("\n## ");
    el("guideIntro").textContent = intro.split("\n")[1];
    const groups = new Set();
    const cards = sections.map((s, i) => {
      const [head, refs, ...body] = s.trim().split("\n"),
        [group, title] = head.split(" | ");
      groups.add(group);
      const card = append(cardsRoot, "details", "");
      card.open = i === 0;
      const summary = append(card, "summary", title + " "),
        counter = append(summary, "span", "");
      append(card, "small", group);
      const checks = [];
      let pending = null;
      const flush = () => {
        if (!pending) return;
        addCheck(card, pending.action, pending.detail.join(" "), checks, {
          key: title + " · " + pending.action,
          values: evidenceValues,
        });
        pending = null;
      };
      for (const line of body) {
        if (line.startsWith("- [ ] ")) {
          flush();
          pending = { action: line.slice(6).trim(), detail: [] };
          continue;
        }
        if (pending && /^\s+\S/.test(line)) {
          pending.detail.push(line.trim());
          continue;
        }
        flush();
        if (line.trim()) append(card, "p", line);
      }
      flush();
      if (title === "Controller identity on the phone") {
        mountIdentityRecord(card);
        card.open = true;
      }
      const footer = append(card, "footer", "");
      for (const key of refs.slice(9).split(" ")) {
        const ref = sources[key],
          link = append(footer, "a", ref.kind + " · " + ref.label);
        link.href = ref.url;
        link.target = "_blank";
        link.rel = "noopener noreferrer";
        if (["Owner", "Forum"].includes(ref.kind)) link.className = "owner";
      }
      const update = () =>
        (counter.textContent =
          checks.filter((c) => c.checked).length + " / " + checks.length);
      card.onchange = update;
      update();
      return { card, group, checks, update };
    });
    for (const group of groups)
      el("guideGroup").add(new Option(group, group));
    function filter() {
      const q = el("guideQuery").value.trim().toLowerCase(),
        group = el("guideGroup").value;
      let count = 0;
      for (const item of cards) {
        const match =
          (!group || group === item.group) &&
          q
            .split(/\s+/)
            .every((word) =>
              item.card.textContent.toLowerCase().includes(word),
            );
        item.card.hidden = !match;
        if (match) count++;
        item.card.open = match && Boolean(q || group || item === cards[0]);
      }
      el("guideCount").textContent =
        count + " of " + cards.length + " checklists";
    }
    el("guideQuery").oninput = el("guideGroup").onchange = filter;
    const identity = cards.find(
      (item) => item.card.querySelector("#identityRecord"),
    );
    const keepIdentityOpen = () => {
      if (identity && !identity.card.hidden) identity.card.open = true;
    };
    el("guideClear").onclick = () => {
      for (const item of cards) {
        item.checks.forEach((c) => (c.checked = false));
        item.update();
      }
      el("guideQuery").value = el("guideGroup").value = "";
      filter();
      keepIdentityOpen();
    };
    filter();
    keepIdentityOpen();
    cardsRoot.dataset.ready = "1";
  } catch (e) {
    cardsRoot.dataset.ready = "";
    el("guideIntro").textContent = "Field guide unavailable · " + e.message;
  }
}
