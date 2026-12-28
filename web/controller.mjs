const $ = (id) => document.getElementById(id);

const UPLOAD_EXTENSIONS = [".nc", ".cnc", ".tap", ".eia", ".txt", ".gcode"];
const UPLOAD_NAME_MAX = 254;

function setText(id, value) {
  const el = $(id);
  if (el) el.textContent = value;
}

function printableAscii(value) {
  return [...String(value || "")]
    .filter((ch) => {
      const code = ch.charCodeAt(0);
      return code >= 32 && code < 127;
    })
    .join("");
}

function allowedExtension(name) {
  const lower = name.toLowerCase();
  return UPLOAD_EXTENSIONS.filter((ext) => lower.endsWith(ext)).sort(
    (a, b) => b.length - a.length,
  )[0];
}

export function suggestRemoteName(localName) {
  // A downloaded step of a series, 088-01-name-BLOCKED-1a2b3c4d.nc, is stored as 088-01-name.nc.
  const original = (String(localName || "").split(/[/\\]/).pop() || "").replace(/^(\d{3}-\d{2}-.+)-(?:BLOCKED|REVIEW)-[0-9a-f]{8}(?: ?\(\d+\))?(\.nc)$/i, "$1$2");
  const base = printableAscii(original);
  const ext = allowedExtension(base);
  if (
    base === original &&
    ext &&
    original.length <= UPLOAD_NAME_MAX &&
    /[A-Za-z0-9]/.test(original.slice(0, -ext.length)) &&
    /^[A-Za-z0-9._+-]+$/.test(original)
  ) {
    return original;
  }
  const stemSource = ext ? base.slice(0, -ext.length) : base;
  let stem = stemSource
    .replace(/[^A-Za-z0-9._+-]+/g, "_")
    .replace(/^[._+-]+|[._+-]+$/g, "");
  if (!stem) stem = "part";
  const suffix = ext ? base.slice(-ext.length) : ".nc";
  let remote = stem + suffix;
  if (remote.length > UPLOAD_NAME_MAX) {
    remote = stem.slice(0, UPLOAD_NAME_MAX - suffix.length) + suffix;
  }
  return remote;
}

function render(session) {
  const connected = !!session.connected, status = session.status, looking = !connected && session.auto;
  const run = !status ? "" : status.active === 2 ? "Running" : status.prompt === 0 ? "Waiting for you" : "Idle";
  $("controllerPanel").dataset.state = !connected ? "off" : status?.active === 2 ? "running" : status?.prompt === 0 ? "operator" : "idle";
  setText("controllerState", connected ? run || "Connected" : looking ? "Looking for the machine…" : "Not connected");
  setText("controllerNote", connected
    ? status?.active === 2 ? status.progress + " % of the program read" : "Connected to the machine"
    : looking ? "Is it switched on and on the network? Trying again by itself." : session.error || "Press Connect below.");
  setText("controllerFile", status?.file || "No program");
  $("controllerBar").value = status?.progress ?? 0;
  $("linkJob").hidden = !connected;
  $("followOpen").disabled = !connected;
  setText("controllerId", [session.firmware, session.serial, session.host].filter(Boolean).join(" · "));
  $("controllerConnect").disabled = connected;
  $("controllerDisconnect").disabled = !connected && !session.auto;
  $("controllerUpload").disabled = !connected || status?.active === 2;
  $("controllerTools").disabled = !connected || status?.active === 2;
  setText("controllerBadge", "MACHINE · " + (connected ? (run || "connected").toLowerCase() + (status?.active === 2 ? " " + status.progress + " %" : "") : looking ? "looking…" : "not connected"));
}

export function mountController({ api, setupFor, follow }) {
  let timer = 0;
  let lastRemoteSuggestion = "";
  // One question a second while connected, slower while looking, none while the page is hidden.
  async function pull() {
    clearTimeout(timer);
    let next = 5000;
    try {
      if (!document.hidden) {
        const session = await api("controller");
        render(session);
        if (session.connected) next = 1000;
      }
    } catch (e) {
      setText("controllerState", "No contact with Millroom");
      setText("controllerNote", e.message);
    }
    clearTimeout(timer);
    timer = setTimeout(pull, next);
  }
  document.addEventListener("visibilitychange", () => document.hidden || pull());
  $("followOpen").onclick = follow;
  $("controllerConnect").onclick = async () => {
    $("notice").textContent = "";
    $("controllerConnect").disabled = true;
    try {
      render(await api("controller/connect", { host: $("controllerHostInput").value.trim() }));
    } catch (e) {
      $("notice").textContent = e.message;
    }
    pull();
  };
  $("controllerDisconnect").onclick = async () => {
    try {
      render(await api("controller/disconnect", {}));
    } catch (e) {
      $("notice").textContent = e.message;
    }
  };
  $("controllerTools").onclick = async () => {
    try {
      const result = await api("controller/tools");
      $("controllerToolList").textContent = result.tools.length
        ? result.tools.map((t) => t.index + " · " + t.name).join("\n")
        : "No named tools in indices 1–120";
      render(result.session);
    } catch (e) {
      $("notice").textContent = e.message;
    }
  };
  $("controllerFileInput").onchange = () => {
    const file = $("controllerFileInput").files[0];
    if (!file) return;
    const suggested = suggestRemoteName(file.name);
    const current = $("controllerRemote").value.trim();
    if (!current || current === lastRemoteSuggestion) {
      $("controllerRemote").value = suggested;
    }
    lastRemoteSuggestion = suggested;
  };
  $("controllerUpload").onclick = async () => {
    const file = $("controllerFileInput").files[0];
    if (!file) {
      $("notice").textContent = "Choose a local file to upload";
      return;
    }
    $("notice").textContent = "Sending to the machine's USB drive…";
    try {
      const content = await file.text();
      const remote =
        $("controllerRemote").value.trim() || suggestRemoteName(file.name);
      const result = await api("controller/upload", {
        name: remote,
        content,
        ...(setupFor(content) ? { job: setupFor(content) } : {}),
      });
      $("notice").textContent = "";
      $("controllerTransfer").textContent = "Stored as " + result.uploaded.name + ". Load and start it at the machine.";
      render(result.session);
    } catch (e) {
      $("controllerTransfer").textContent = "Not sent · " + e.message;
      $("notice").textContent = e.message;
    }
  };
  pull();
}
