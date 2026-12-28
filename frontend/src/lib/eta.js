// How far a program is on its way to the screen, and how long it probably still takes. The server gives no
// count while it reviews, so that part goes by the number of lines and by how fast it went the last times in
// this browser. The download is counted. An estimate never claims to be done: only the next stage does that.
export const STAGES = ["get", "check", "receive", "draw"];

// Milliseconds: a fixed part and one for each thousand lines. Measured on 2026-12-24 with 2,000 to 200,000 lines.
const COST = { get: [60, 0], check: [30, 16], receive: [10, 1], draw: [500, 6] };
const usual = (stage, lines) => COST[stage][0] + (COST[stage][1] * lines) / 1000;

// { get, check, receive, draw } in milliseconds. speed says how many times the usual time each stage took.
export const expect = (lines, speed = {}) => Object.fromEntries(STAGES.map((s) => [s, usual(s, lines) * (speed[s] ?? 1)]));

// The speeds after one more program. A short one says little about a long one, so it is not counted.
export function learn(speed, lines, took) {
  if (!(lines >= 2000)) return speed;
  const next = { ...speed };
  for (const stage of ["check", "receive", "draw"]) {
    if (!(took[stage] >= 0)) continue;
    const seen = Math.min(100, Math.max(0.05, took[stage] / usual(stage, lines)));
    next[stage] = speed[stage] == null ? seen : (speed[stage] + seen) / 2;
  }
  return next;
}

// Straight on to 80 %, then ever slower: a stage that takes longer than expected keeps moving and never fills.
const creep = (x) => (x <= 0.8 ? x : 1 - 0.2 * Math.exp(-(x - 0.8) / 0.2));

// stage and the milliseconds in it. counted: the part of this stage that is known to be done, if it is counted.
// Gives { part: 0 to 1, left: milliseconds, late }.
export function progress(expected, stage, elapsed, counted = null) {
  const at = STAGES.indexOf(stage), total = STAGES.reduce((n, s) => n + expected[s], 0);
  const sum = (stages) => stages.reduce((n, s) => n + expected[s], 0);
  const here = expected[stage], inside = counted ?? creep(elapsed / here);
  const left = counted > 0.05 ? (elapsed / counted) * (1 - counted) : Math.max(0, here - elapsed);
  return {
    part: (sum(STAGES.slice(0, at)) + here * inside) / total,
    left: left + sum(STAGES.slice(at + 1)),
    late: counted == null && elapsed > here * 1.3 + 1000,
  };
}

export function etaText({ left, late }) {
  if (late) return "Taking longer than expected";
  const seconds = Math.ceil(left / 1000);
  if (seconds <= 1) return "Nearly done";
  return seconds < 90 ? "About " + seconds + " seconds left" : "About " + Math.round(seconds / 60) + " minutes left";
}
