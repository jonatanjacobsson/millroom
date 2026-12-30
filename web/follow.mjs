// Follow a running program on the controller. Read only: it never sends motion, start, hold or stop.
// The link reports percent and a run clock in seconds, not position. The percent counts lines the
// controller has READ, about READ_AHEAD lines before the cutter gets there. Both constants come from two
// recorded runs (research/masso/controller-link.md), so a place found that way is an estimate.
// MASSO Link 3 also gives pictures of the screen, and Millroom reads the axes and the line from them some seconds
// apart (rust/crates/masso/src/link3/screen.rs). Such a reading goes before the percent: see placeOf and fix.
// The picture runs on its own clock through a motion plan with the machine's acceleration. The answers
// only steer how fast that clock goes, so the cutter never jumps unless contact was lost for a while.

export const READ_AHEAD = 230; // lines
export const RATE = 0.98; // planned seconds done per second on the clock
// MASSO F1, docs/axis-limits.json. CORNER is an assumption: how far a corner
// may be rounded decides the speed through it, and MASSO does not say.
export const AXES = { feed: [10160, 10160, 7620, 6000], accel: 500, corner: 0.05 };
const CLOCK = 256;

// Every move gets a speed at its start, middle and end: up and down with the acceleration, slower in corners.
export function makePlan(moves, lines, { feed: top, accel, corner } = AXES) {
  const n = moves.length;
  const length = new Float64Array(n), cruise = new Float64Array(n), enter = new Float64Array(n + 1), ends = new Float64Array(n);
  let before = null;
  for (let i = 0; i < n; i++) {
    const m = moves[i], d = [0, 1, 2].map((k) => m.to[k] - m.from[k]).concat((m.a1 ?? 0) - (m.a0 ?? 0)), L = Math.hypot(...d);
    length[i] = L;
    if (L < 1e-9) continue; // a pause in place
    const u = d.map((v) => v / L);
    let v = Math.min(...u.map((c, k) => (Math.abs(c) > 1e-9 ? top[k] / 60 / Math.abs(c) : Infinity)));
    // F counts a degree of A as a millimetre, or under G93 gives the time of the block: see timing.mjs.
    if (!m.rapid && m.feed > 0) v = Math.min(v, m.inverse ? (L * m.feed) / (m.share ?? 1) / 60 : m.feed / 60);
    cruise[i] = v;
    if (before) {
      const cos = u.reduce((sum, c, k) => sum + c * before.u[k], 0);
      const half = Math.sqrt(Math.max(0, (1 + cos) / 2)); // 1 straight on, 0 turning back
      const turn = half > 0.99999 ? Infinity : Math.sqrt((accel * corner * half) / (1 - half));
      enter[i] = m.rapid !== before.rapid ? 0 : Math.min(v, before.v, turn);
    }
    before = { u, v, rapid: m.rapid };
  }
  for (let i = n - 1, v = 0; i >= 0; i--) if (length[i]) v = enter[i] = Math.min(enter[i], Math.sqrt(v * v + 2 * accel * length[i]));
  let s = 0, v = 0;
  const leave = new Float64Array(n);
  let last = -1;
  for (let i = 0; i < n; i++) {
    if (!length[i]) continue;
    if (last >= 0) {
      enter[i] = Math.min(enter[i], Math.sqrt(enter[last] ** 2 + 2 * accel * length[last]));
      leave[last] = enter[i];
    }
    last = i;
  }
  for (let i = 0; i < n; i++) {
    if (length[i]) s += profile(length[i], enter[i], cruise[i], leave[i], accel).total;
    ends[i] = s;
  }
  return { moves, ends, lines, total: s, length, enter, cruise, leave, accel };
}
function profile(L, v0, top, v1, a) {
  const peak = Math.max(v0, v1, Math.min(top, Math.sqrt(a * L + (v0 * v0 + v1 * v1) / 2)));
  const up = (peak - v0) / a, down = (peak - v1) / a;
  const flat = Math.max(0, L - ((v0 + peak) * up + (v1 + peak) * down) / 2) / peak;
  return { peak, up, down, flat, total: up + flat + down };
}

function firstAt(n, test) {
  let lo = 0, hi = n;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (test(mid)) hi = mid; else lo = mid + 1;
  }
  return lo;
}
export function timeOfLine(plan, line) {
  const i = firstAt(plan.moves.length, (k) => plan.moves[k].line >= line);
  return i ? plan.ends[i - 1] : 0;
}
// Fractional move number at a time, for the viewer.
export function indexAt(plan, s) {
  const n = plan.moves.length, i = firstAt(n, (k) => plan.ends[k] > s);
  if (i >= n) return n;
  const start = i ? plan.ends[i - 1] : 0;
  const L = plan.length[i], v0 = plan.enter[i], v1 = plan.leave[i], a = plan.accel;
  const p = profile(L, v0, plan.cruise[i], v1, a), t = Math.max(0, s - start), rest = Math.max(0, p.total - t);
  const gone = t < p.up ? v0 * t + (a * t * t) / 2
    : rest < p.down ? L - v1 * rest - (a * rest * rest) / 2
      : ((v0 + p.peak) * p.up) / 2 + p.peak * (t - p.up);
  return i + Math.max(0, Math.min(1, gone / L));
}
// Where the cutter should be when the controller has read `percent` of the file; null when it cannot tell.
export function timeOfPercent(plan, percent) {
  const line = (percent * plan.lines) / 100 - READ_AHEAD;
  return line <= 0 || percent >= 100 ? null : timeOfLine(plan, line);
}

// The time in the plan when the machine stood where a reading of its screen says; null when it cannot tell.
// The marked line may be read ahead of the cut, so the position decides between the lines near it. Without a line
// only the moves around `near`, the present estimate, are looked at: the same place is often cut many times.
const NEAR_LINE = 3, AROUND = 120; // lines, s
export function placeOf(plan, { line = null, work = null }, near) {
  const { moves, ends } = plan, n = moves.length;
  const turns = moves.some((m) => m.a0 || m.a1);
  const axes = ["x", "y", "z", ...(turns ? ["a"] : [])].map((name, k) => [k, work?.[name]]);
  const known = axes.filter(([, v]) => Number.isFinite(v)), all = known.length === axes.length;
  let best = null;
  if (all || (line !== null && known.length > 1)) {
    const back = all ? READ_AHEAD + 30 : NEAR_LINE;
    const from = line === null ? firstAt(n, (k) => ends[k] >= near - AROUND) : firstAt(n, (k) => moves[k].line >= line - back);
    const to = line === null ? firstAt(n, (k) => ends[k] > near + AROUND) + 1 : firstAt(n, (k) => moves[k].line > line + NEAR_LINE);
    for (let i = from; i < Math.min(n, to); i++) {
      const m = moves[i];
      let up = 0, down = 0;
      const legs = known.map(([k, v]) => {
        const a = k < 3 ? m.from[k] : (m.a0 ?? 0), d = (k < 3 ? m.to[k] : (m.a1 ?? 0)) - a;
        up += (v - a) * d;
        down += d * d;
        return [v - a, d];
      });
      const u = down ? Math.max(0, Math.min(1, up / down)) : 0;
      const off = Math.hypot(...legs.map(([v, d]) => v - u * d));
      // The axes of a picture are not from exactly the same moment, so a fast move may be read a little beside its path.
      if (off > 0.05 + Math.min(4, plan.cruise[i] * 0.1)) continue;
      const time = timeInMove(plan, i, u), marked = line !== null && Math.abs(m.line - line) <= NEAR_LINE;
      const score = off * 5 + (marked ? Math.abs(m.line - line) * 2 - 1000 : Math.abs(time - near) / 10);
      if (!best || score < best.score) best = { time, score, kind: "position" };
    }
  }
  if (best) return { time: best.time, kind: best.kind };
  return line === null ? null : { time: timeOfLine(plan, line), kind: "line" };
}
function timeInMove(plan, i, u) {
  let lo = i ? plan.ends[i - 1] : 0, hi = plan.ends[i];
  for (let k = 0; k < 24; k++) {
    const mid = (lo + hi) / 2;
    if (indexAt(plan, mid) < i + u) lo = mid; else hi = mid;
  }
  return (lo + hi) / 2;
}

// How the picture is steered towards the estimate. Speeds are times the normal one.
export const STEER = {
  settle: 10, // s, an error is worked off over about this long
  slow: 0.35, fast: 1.8, end: 4, // slowest and fastest while running, fastest once the machine is done
  change: 0.35, // how much the speed may change per second
  stop: 2.5, // the same when the machine stands still
  jump: 45, // s of error that means contact was lost: go straight there
  gap: 5, // s without a picture, such as a hidden page
  sure: 4, // s of error after a reading of the machine's screen: go straight there
  trust: 20, // s that such a reading goes before the percent
};

export function createTracker(plan) {
  let shown = 0, speed = 0, seen = null, jump = true;
  let s = 0, last = null, at = 0, state = "waiting", still = 0, joined = false;
  let ran = false; // the program's clock was seen going: V6 says 100 % for some seconds before a start, with the clock still
  let real = null, pace = 1; // the last reading of the screen, and the speed set at the machine
  const ago = (now) => (real ? (now - real.at) / 1000 : Infinity);
  // One reading of the machine's screen, taken `age` seconds ago.
  function fix(reading, age, now) {
    if (state !== "running" && state !== "held") return;
    pace = reading.feed_percent > 0 ? Math.max(0.1, Math.min(2, reading.feed_percent / 100)) : 1;
    const moved = state === "running" ? Math.max(0, age) * RATE * pace : 0;
    const found = placeOf(plan, reading, Math.max(0, s + (state === "running" ? ((now - at) / 1000) * RATE * pace : 0) - moved));
    if (!found) return;
    s = Math.min(plan.total, found.time + moved - (state === "running" ? ((now - at) / 1000) * RATE * pace : 0));
    if (!real || Math.abs(found.time + moved - shown) > STEER.sure) jump = true;
    real = { at: now - age * 1000, kind: found.kind, line: reading.line ?? null };
  }
  function update(status, now) {
    if (!status) return;
    const running = status.active === 2, p = status.progress, clock = status.clock_s ?? status.line;
    const wall = last ? (now - at) / 1000 : 0;
    const went = last ? (clock - last.clock + CLOCK) % CLOCK : 0;
    const forward = wall > 200 || (went > 0 && went <= wall + 5);
    const fresh = running && (last ? (state === "waiting" || state === "finished" || p < last.progress - 1) : false);
    if (!last && running) {
      // Opened in the middle of a run: percent is all there is.
      s = p >= 100 ? timeOfLine(plan, plan.lines - READ_AHEAD) : timeOfPercent(plan, p + 0.5) ?? Math.min(clock * RATE, plan.total);
      joined = true;
    } else if (fresh) {
      s = 0;
      jump = true;
      joined = false;
      ran = false;
      real = null;
      pace = 1;
    } else if (running) {
      ran ||= forward;
      let dt = went;
      if (dt > wall + 5) dt = wall; // the clock byte wrapped or the page slept
      if (wall > 200) dt = wall;
      still = dt > 0 ? 0 : still + wall;
      s += dt * RATE * pace;
      const target = ago(now) > STEER.trust && (p !== last.progress || wall > 60) ? timeOfPercent(plan, p) : null;
      if (target !== null) s += (Math.abs(target - s) > 90 ? 1 : 0.4) * (target - s);
    }
    if (status.prompt === 0) state = "operator";
    else if (running) state = still > 4 ? "held" : "running";
    else if (last && (state === "running" || state === "held" || state === "operator")) {
      ran ||= forward;
      state = p < 100 && last.progress < 100 ? "stopped" : ran ? "finished" : "waiting"; // the percent goes back to 0 some seconds after the end
      if (state === "finished") s = plan.total;
    } else if (!last) state = "waiting";
    s = Math.max(0, Math.min(plan.total, s));
    last = { progress: p, clock };
    at = now;
  }
  function read(now) {
    const running = state === "running", rate = RATE * pace;
    const goal = Math.min(plan.total, s + (running ? Math.min(40, (now - at) / 1000) * rate : 0));
    const dt = seen === null ? Infinity : (now - seen) / 1000;
    seen = now;
    if (jump || dt > STEER.gap || Math.abs(goal - shown) > STEER.jump) {
      shown = goal;
      speed = running ? 1 : 0;
      jump = false;
    } else {
      for (let left = Math.max(0, dt); left > 1e-9; left -= 0.05) {
        const h = Math.min(0.05, left), off = goal - left * (running ? rate : 0) - shown;
        // Never backwards: ahead of the machine it goes slower until the machine is there.
        const want = running ? Math.max(STEER.slow, Math.min(STEER.fast, 1 + (off * Math.abs(off)) / (Math.abs(off) + 2) / STEER.settle / rate))
          : state === "finished" ? Math.min(STEER.end, off) : 0;
        const most = (running ? STEER.change : STEER.stop) * h;
        speed = Math.max(0, speed + Math.max(-most, Math.min(most, want - speed)));
        shown = Math.min(plan.total, shown + speed * rate * h);
      }
      if (state === "finished" && plan.total - shown < 0.05) shown = plan.total;
    }
    const time = shown;
    const index = indexAt(plan, time);
    const move = plan.moves[Math.min(plan.moves.length - 1, Math.floor(index))];
    return { state, time, goal, speed, index, line: move?.line ?? 0, left: (plan.total - time) / rate, joined, real: real && { kind: real.kind, line: real.line, age_s: ago(now) } };
  }
  return { update, fix, read };
}

export function clockText(seconds) {
  const m = Math.max(0, Math.round(seconds / 60));
  return m >= 60 ? Math.floor(m / 60) + " h " + (m % 60) + " min" : m < 1 ? "under 1 min" : m + " min";
}

// Seconds that a run (from /api/runs) has cut longer than expected, 0 while it is within what an estimate can be
// wrong by. What it waited is not counted. before: how long the last whole run of the same program cut.
export function overtime(run, plan, before = null) {
  const expected = before ?? (plan ? plan.total / RATE : null);
  if (!run || run.state !== "running" || run.joined || expected === null) return 0;
  const over = run.cut_s - expected;
  return over > 60 + expected * (before === null ? 0.2 : 0.05) ? over : 0;
}

const WORDS = {
  waiting: "Waiting for start at the machine",
  running: "Running",
  held: "Standing still · check the machine",
  operator: "Waiting for you at the machine",
  stopped: "Stopped before the end",
  finished: "Finished",
};

// `program` returns { moves, lines, name } for the program shown now, `open` shows a kept one.
export function mountFollow({ api, program, open, move, busy, wait = () => {} }) {
  const $ = (id) => document.getElementById(id);
  let on = false, timer = 0, frame = 0, tracker = null, plan = null, key = "", file = "", match = "", drawn = 0, placed = -1, asking = false, quiet = 0;
  function show(state, text, place = "") {
    $("followBox").dataset.state = state;
    $("followState").textContent = text;
    $("followPlace").textContent = place;
  }
  async function prepare(name) {
    file = name;
    key = "";
    match = "";
    show("loading", "Loading " + name);
    wait("Loading " + name);
    try {
      const kept = await api("controller/program/" + encodeURIComponent(name));
      await open({ ...kept.job, source: kept.source });
      match = "copy of the stored file";
    } catch {
      match = "program open in the app, not confirmed as the same file";
    } finally {
      wait("");
    }
  }
  async function poll() {
    if (asking || !on) return;
    asking = true;
    try {
      const session = await api("controller");
      if (!on) return;
      wait("");
      const status = session.status;
      if (!session.connected || !status) {
        tracker = null;
        return show("off", session.auto ? "Looking for the machine…" : "Not connected", session.auto ? "It connects by itself when the machine answers." : "Connect under F6.");
      }
      if (!status.file) {
        tracker = null;
        return show("off", "No program loaded at the machine");
      }
      if (status.file !== file) {
        tracker = null;
        await prepare(status.file);
      }
      const now = program();
      if (!now?.moves.length) return show("off", WORDS[status.active === 2 ? "running" : "waiting"] + " · " + status.progress + " %",
        status.file + " · open the same program under F6 to see it in 3D");
      if (now.id !== key) {
        key = now.id;
        plan = makePlan(now.moves, now.lines);
        tracker = null;
      }
      tracker ??= createTracker(plan);
      quiet = session.quiet_s > 4 ? Math.round(session.quiet_s) : 0;
      // An old answer says nothing new: keep going on the estimate until the controller answers again.
      if (!quiet) tracker.update(status, performance.now());
    } catch (e) {
      wait("");
      show("off", "No contact", e.message);
    } finally {
      asking = false;
    }
  }
  function draw(now) {
    if (!on) return;
    frame = requestAnimationFrame(draw);
    if (!tracker) return;
    const r = tracker.read(now), text = now - drawn >= 250;
    if (r.index !== placed || text) move((placed = r.index));
    if (!text) return;
    drawn = now;
    show(quiet ? "off" : r.state, quiet ? "No answer for " + quiet + " s · showing the estimate" : WORDS[r.state], file + " · " + match);
    $("followLine").textContent = "about L" + r.line + " of " + plan.lines;
    $("followLeft").textContent = r.state === "finished" ? "done" : "about " + clockText(r.left) + " left";
    $("followBar").value = plan.total ? (r.time / plan.total) * 100 : 0;
  }
  function set(value) {
    on = value;
    $("follow").classList.toggle("primary", on);
    $("follow").setAttribute("aria-pressed", String(on));
    $("followBox").hidden = !on;
    busy(on);
    clearInterval(timer);
    cancelAnimationFrame(frame);
    tracker = null;
    file = key = "";
    $("followLine").textContent = $("followLeft").textContent = "";
    $("followBar").value = 0;
    wait(on ? "Asking the machine" : "");
    if (!on) return;
    show("loading", "Asking the machine");
    poll();
    timer = setInterval(poll, 1000);
    frame = requestAnimationFrame(draw);
  }
  $("follow").onclick = () => set(!on);
  if (/^#follow$/i.test(location.hash)) set(true);
  return { set, get on() { return on; } };
}
