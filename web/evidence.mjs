const KEYS = {
  f7: "millroom.f7.evidence",
  f8: "millroom.f8.evidence",
};
const VALUE_MAX = 240;
const pending = { f7: null, f8: null };
const dirty = { f7: {}, f8: {} };

export function clip(value, max = VALUE_MAX) {
  return String(value ?? "")
    .replace(/[\u0000-\u001f\u007f]/g, "")
    .trim()
    .slice(0, max);
}

function emptyMap() {
  return {};
}

function readLocal(page) {
  try {
    const raw = JSON.parse(localStorage.getItem(KEYS[page]) || "null");
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) return emptyMap();
    const values = emptyMap();
    for (const [key, value] of Object.entries(raw)) {
      const name = clip(key, 200);
      const text = clip(value);
      if (name && text) values[name] = text;
    }
    return values;
  } catch {
    return emptyMap();
  }
}

function writeLocal(page, values) {
  try {
    localStorage.setItem(KEYS[page], JSON.stringify(values));
    return true;
  } catch {
    return false;
  }
}

async function readRemote() {
  const response = await fetch("/api/evidence");
  if (!response.ok) throw Error("evidence unavailable");
  const body = await response.json();
  if (!body || typeof body !== "object") throw Error("evidence unavailable");
  return body;
}

async function writeRemote(page, values) {
  const response = await fetch("/api/evidence", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ page, values }),
  });
  const body = await response.json();
  if (!response.ok) throw Error(body.error || "evidence save failed");
  return body;
}

function merge(local, remote) {
  const values = emptyMap();
  const source = remote && typeof remote === "object" ? remote : {};
  for (const [key, value] of Object.entries(source)) {
    const name = clip(key, 200);
    const text = clip(value);
    if (name && text) values[name] = text;
  }
  for (const [key, value] of Object.entries(local)) {
    if (value) values[key] = value;
  }
  return values;
}

export async function loadEvidence(page) {
  const local = readLocal(page);
  try {
    const remote = await readRemote();
    const values = merge(local, remote[page]);
    writeLocal(page, values);
    const unsynced = {};
    for (const [key, value] of Object.entries(local)) {
      if (value && clip(remote[page]?.[key]) !== value) unsynced[key] = value;
    }
    if (Object.keys(unsynced).length)
      writeRemote(page, unsynced).catch(() => {
        /* Keep the browser copy if the host is unreachable. */
      });
    return values;
  } catch {
    return local;
  }
}

export function saveEvidence(page, key, value, values) {
  const name = clip(key, 200);
  const text = clip(value);
  if (!name) return values;
  if (text) values[name] = text;
  else delete values[name];
  writeLocal(page, values);
  dirty[page][name] = text;
  clearTimeout(pending[page]);
  pending[page] = setTimeout(() => {
    const batch = dirty[page];
    dirty[page] = {};
    writeRemote(page, batch).catch(() => {
      /* Keep the browser copy if the host is unreachable. */
    });
  }, 200);
  return values;
}

export function recorded(values, key) {
  return clip(values?.[key] || "");
}
