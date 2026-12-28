// Programmed playback time from path length and F words. Never invents a feed.
// Rapids and missing F stay duration-unknown, and so do the archive replays on the rotary axis.
// F when A turns was timed on the workshop's MASSO (5-Axis v5.09) on 2026-12-26 with examples/four-axis/timing.nc:
// under G94 a degree counts as a millimetre beside X, Y and Z, and G93 is followed.

export const A_FEED_MAX = 6000; // deg/min, docs/axis-limits.json

export const PREVIEW_UNKNOWN_MS = 250;
export const PREVIEW_UNVERIFIED_TOTAL_MS = 60000;
export const PREVIEW_UNVERIFIED_SEGMENT_MS = 800;

export function distanceMm(move) {
  return Math.hypot(
    move.to[0] - move.from[0],
    move.to[1] - move.from[1],
    move.to[2] - move.from[2],
  );
}

export function segmentTiming(move, { rotary = false } = {}) {
  const dist = distanceMm(move);
  const dang = Math.abs((move.a1 ?? 0) - (move.a0 ?? 0));
  if (rotary) {
    return {
      dist,
      seconds: null,
      known: false,
      reason: "rotary feed units unverified",
    };
  }
  if (move.rapid) {
    return {
      dist,
      seconds: null,
      known: false,
      reason: "rapid rate unverified",
    };
  }
  const feed = move.feed;
  if (!Number.isFinite(feed) || feed <= 0) {
    return {
      dist,
      seconds: null,
      known: false,
      reason: "feed missing",
    };
  }
  return {
    dist,
    seconds: 60 * Math.max(dang / A_FEED_MAX, move.inverse ? (move.share ?? 1) / feed : Math.hypot(dist, dang) / feed),
    known: true,
    reason: null,
    feed,
  };
}

function previewMs(count) {
  if (count <= 0) return PREVIEW_UNVERIFIED_SEGMENT_MS;
  return Math.min(
    PREVIEW_UNVERIFIED_SEGMENT_MS,
    PREVIEW_UNVERIFIED_TOTAL_MS / count,
  );
}

export function planTiming(moves, { rotary = false } = {}) {
  const segments = moves.map((move) => segmentTiming(move, { rotary }));
  const unknownCount = segments.filter((s) => !s.known).length;
  const knownSeconds = segments.reduce(
    (sum, s) => sum + (s.known ? s.seconds : 0),
    0,
  );
  const previewOnly = moves.length > 0 && unknownCount === moves.length;
  const fallback = previewMs(moves.length);
  for (const segment of segments) {
    segment.playMs = segment.known
      ? segment.seconds * 1000
      : previewOnly
        ? fallback
        : PREVIEW_UNKNOWN_MS;
  }
  return {
    segments,
    knownSeconds,
    unknownCount,
    previewOnly,
    rotary: !!rotary,
  };
}

export function lineEnd(moves, t) {
  if (!moves.length) return 0;
  let next = Math.min(moves.length, Math.floor(t) + 1);
  const line = moves[Math.min(moves.length - 1, Math.floor(t))].line;
  while (next < moves.length && moves[next].line === line) next++;
  return next;
}

export function advanceTiming(plan, moves, t, dtMs, { single = false } = {}) {
  if (!moves.length || !plan) return t;
  const limit = single ? lineEnd(moves, t) : moves.length;
  let remain = Math.max(0, dtMs);
  let index = Math.max(0, Math.min(moves.length, t));
  while (remain > 0 && index < limit) {
    const i = Math.min(moves.length - 1, Math.floor(index));
    const u = index - i;
    const playMs = plan.segments[i]?.playMs ?? PREVIEW_UNKNOWN_MS;
    if (!(playMs > 0)) {
      index = i + 1;
      continue;
    }
    const left = (1 - u) * playMs;
    if (remain < left) {
      index += remain / playMs;
      remain = 0;
    } else {
      remain -= left;
      index = i + 1;
    }
  }
  return Math.min(limit, index);
}

export function clockAt(plan, t) {
  if (!plan?.segments.length) {
    return { knownSeconds: 0, unknown: false, previewOnly: false };
  }
  let remain = Math.max(0, Math.min(plan.segments.length, t));
  let knownSeconds = 0;
  let unknown = false;
  for (const segment of plan.segments) {
    if (remain <= 0) break;
    const u = Math.min(1, remain);
    if (segment.known) knownSeconds += segment.seconds * u;
    else unknown = true;
    remain -= 1;
  }
  return {
    knownSeconds,
    unknown,
    previewOnly: plan.previewOnly,
    totalKnownSeconds: plan.knownSeconds,
    unknownCount: plan.unknownCount,
  };
}

export function timingLabel(plan) {
  if (!plan) return "timing unavailable";
  if (plan.previewOnly) {
    return plan.rotary
      ? "rotary feed units unverified · preview timing"
      : "programmed duration unknown · preview timing";
  }
  const known = plan.knownSeconds.toFixed(1) + " s programmed feed";
  return plan.unknownCount
    ? known + " · " + plan.unknownCount + " duration unknown"
    : known;
}
