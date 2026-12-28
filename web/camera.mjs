const $ = (id) => document.getElementById(id);
const KEY = "millroom.cameraUrl";

function allowed(url) {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

function show(url) {
  const frame = $("cameraFrame");
  if (!allowed(url)) {
    $("cameraStatus").textContent = "Enter an http(s) streaming URL.";
    frame.hidden = true;
    frame.removeAttribute("src");
    return;
  }
  localStorage.setItem(KEY, url);
  $("cameraUrl").value = url;
  frame.hidden = false;
  frame.src = url;
  $("cameraStatus").textContent =
    "Inspection only · not machine control · " + url;
}

function fillStreams(report) {
  const select = $("cameraStreams");
  const options = [new Option("No stream selected", "")];
  for (const server of report.go2rtc || []) {
    for (const stream of server.streams || []) {
      options.push(
        new Option(server.host + " · " + stream.name, stream.stream_url),
      );
    }
  }
  select.replaceChildren(...options);
  const names = (report.go2rtc || []).flatMap((s) =>
    (s.streams || []).map((x) => x.name),
  );
  const ha = (report.ha || []).map((h) => h.url).join(", ") || "none";
  $("cameraStatus").textContent =
    "HA: " +
    ha +
    " · go2rtc streams: " +
    (names.join(", ") || "none") +
    " · inspection only, not machine control";
}

export function mountCamera({ api }) {
  const saved = localStorage.getItem(KEY) || "";
  if (saved) $("cameraUrl").value = saved;
  $("cameraToggle").onclick = () => {
    const pane = $("cameraPane");
    pane.hidden = !pane.hidden;
    $("cameraToggle").classList.toggle("primary", !pane.hidden);
    if (!pane.hidden && saved && !$("cameraFrame").src) show(saved);
  };
  $("cameraAdd").onclick = () => show($("cameraUrl").value.trim());
  $("cameraStreams").onchange = () => {
    if ($("cameraStreams").value) show($("cameraStreams").value);
  };
  $("cameraDiscover").onclick = async () => {
    $("cameraStatus").textContent = "Discovering local go2rtc / Home Assistant…";
    try {
      const report = await api("cameras", { scan: true });
      fillStreams(report);
      const cnc = (report.go2rtc || [])
        .flatMap((s) => s.streams || [])
        .find((s) => s.name === "CNC");
      if (cnc) {
        $("cameraStreams").value = cnc.stream_url;
        show(cnc.stream_url);
        $("cameraPane").hidden = false;
      }
    } catch (e) {
      $("cameraStatus").textContent = e.message;
    }
  };
}
