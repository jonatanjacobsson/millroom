// The app under one address with the stage, and a simulated machine in place of the link to a controller.
// Every /api/controller call is answered here and never reaches the server, so a recording cannot talk to a real one.
import fs from "node:fs";
import http from "node:http";
import path from "node:path";

const TYPES = { ".html": "text/html; charset=utf-8", ".css": "text/css", ".js": "text/javascript" };

// now() gives seconds: the time of the video, or real time.
export async function startProxy(workshop, stage, now = () => Date.now() / 1000) {
  const upstream = new URL(workshop);
  const machine = { connected: false, kept: null, run: null, more: null }; // run: { progress, clock, since }, more: what only MASSO Link 3 tells
  const snapshot = () => {
    const file = machine.kept?.name ?? "", run = machine.run, clock = run ? Math.floor(run.clock + now() - run.since) % 256 : 0;
    const status = { progress: run?.progress ?? 0, active: run ? 2 : 0, undecoded_byte7: 255, job_count: 1, prompt: machine.more?.waiting ? 0 : 255, clock_s: clock, file, summary: "simulated" };
    return { connected: machine.connected, host: "simulated", documented_host: "simulated", firmware: "simulated", serial: null, status: machine.connected ? status : null, quiet_s: machine.connected ? 0 : null, error: null, auto: false, capabilities: {}, notes: [], ...(machine.more && { backend: "link3", machine: machine.more }) };
  };
  const answer = (route, data) => {
    if (route.startsWith("/program/")) return machine.kept && { job: machine.kept.job, source: machine.kept.content };
    if (route === "/connect") machine.connected = true;
    else if (route === "/disconnect") machine.connected = false;
    else if (route === "/upload") {
      machine.kept = data;
      return { uploaded: { name: data.name }, session: snapshot() };
    } else if (route) return null;
    return snapshot();
  };
  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, "http://x");
    if (url.pathname.startsWith("/api/controller")) {
      let body = "";
      for await (const part of req) body += part;
      const found = answer(url.pathname.slice("/api/controller".length), body && JSON.parse(body));
      res.writeHead(found ? 200 : 404, { "Content-Type": "application/json" });
      return res.end(JSON.stringify(found ?? { error: "not in the simulated machine" }));
    }
    if (url.pathname.startsWith("/__demo/")) {
      const file = path.join(stage, path.basename(url.pathname));
      if (!fs.existsSync(file)) return res.writeHead(404).end();
      res.writeHead(200, { "Content-Type": TYPES[path.extname(file)] ?? "application/octet-stream", "Cache-Control": "no-store" });
      return res.end(fs.readFileSync(file));
    }
    const headers = { ...req.headers, host: upstream.host };
    if (headers.origin) headers.origin = upstream.origin;
    delete headers.referer;
    const up = http.request({ host: upstream.hostname, port: upstream.port, path: req.url, method: req.method, headers }, (ur) => {
      res.writeHead(ur.statusCode, ur.headers);
      ur.pipe(res);
    });
    up.on("error", () => { if (!res.headersSent) res.writeHead(502); res.end(); });
    res.on("close", () => up.destroy());
    req.pipe(up);
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  return { url: `http://127.0.0.1:${server.address().port}`, machine, close: () => server.close() };
}
