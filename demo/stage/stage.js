// Millroom demo stage. Deterministic: every frame is a pure function of the
// storyboard time t, plus the real state of the app in the iframe.
// The page clock (performance.now, Date, requestAnimationFrame) is the fake
// clock installed by record.mjs, so the app animates exactly dt per frame.
(() => {
  const $ = (id) => document.getElementById(id);
  const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
  const lerp = (a, b, u) => a + (b - a) * u;
  const easeIO = (u) => (u < 0.5 ? 4 * u * u * u : 1 - Math.pow(-2 * u + 2, 3) / 2);
  const FRAMES = { app: $("f-app") };
  const ZOOM = 4 / 3; // of the iframe in stage.css
  const LAYERS = { app: $("L-app"), chat: $("L-chat") };
  let SB, STR, scenes = [], captures = {};
  const cam = {}, ptrPos = {}, layerState = {};
  const fired = new Set(), memo = {};

  const text = (key, vars) => {
    let s = STR[key];
    if (s == null) return key.startsWith("=") ? key.slice(1) : "[" + key + "]";
    if (vars) s = s.replace(/\{(\w+)\}/g, (_, k) => (vars[k] ?? "{" + k + "}"));
    return s;
  };

  // ---------- geometry helpers ----------
  function findEl(frame, a) {
    const doc = FRAMES[frame].contentDocument;
    if (!doc || !a.sel) return null;
    let list = [...doc.querySelectorAll(a.sel)];
    if (a.text) list = list.filter((e) => (e.textContent || "").includes(a.text));
    return list[a.nth || 0] || null;
  }
  const zoomed = (el) => {
    const r = el.getBoundingClientRect();
    return new DOMRect(r.x * ZOOM, r.y * ZOOM, r.width * ZOOM, r.height * ZOOM);
  };
  function centerOf(frame, a) {
    if (a.xy) return { x: a.xy[0], y: a.xy[1] };
    const el = findEl(frame, a);
    if (!el) return null;
    const r = zoomed(el);
    const o = a.off || [0.5, 0.5];
    return { x: r.left + r.width * o[0], y: r.top + r.height * o[1], r };
  }

  // ---------- scenes ----------
  function build(sb) {
    let t = 0;
    scenes = sb.scenes.map((s) => {
      const o = { ...s, start: t, end: t + s.dur };
      t += s.dur;
      return o;
    });
    SB.total = t;
  }
  const sceneAt = (t) => scenes.find((s) => t >= s.start && t < s.end) || scenes[scenes.length - 1];
  const sceneIdx = (s) => scenes.indexOf(s);

  const DEF_LAYER = { x: 0, y: 0, s: 1, o: 0, r: 0 };
  const layerTarget = (scene, name) => ({ ...DEF_LAYER, ...((scene.layers || {})[name] || {}) });
  function applyLayers(t, scene) {
    const i = sceneIdx(scene);
    const trans = scene.trans ?? 0.7;
    const u = easeIO(clamp((t - scene.start) / Math.max(trans, 0.001), 0, 1));
    for (const name of Object.keys(LAYERS)) {
      const to = layerTarget(scene, name);
      const from = i > 0 ? layerTarget(scenes[i - 1], name) : to;
      const v = {};
      for (const k of Object.keys(DEF_LAYER)) v[k] = lerp(from[k], to[k], u);
      const el = LAYERS[name];
      el.style.opacity = v.o;
      el.style.transform = `translate(${v.x}px,${v.y}px) scale(${v.s})`;
      el.style.borderRadius = v.r + "px";
      el.style.boxShadow = v.r ? "0 20px 70px rgba(0,0,0,.65),0 0 0 2px rgba(99,206,217,.35)" : "none";
      el.style.zIndex = name === (scene.top || scene.frame) ? "10" : "1";
      const fr = FRAMES[name]; if (fr) fr.style.pointerEvents = name === scene.frame ? "auto" : "none";
      layerState[name] = v;
    }
  }

  // ---------- camera ----------
  function camTarget(frame, k) {
    if (k.z != null && k.cx != null) return { cx: k.cx, cy: k.cy, z: k.z };
    let r = k.rect;
    if (!r && k.sel) {
      const c = centerOf(frame, k);
      if (c && c.r) {
        const pad = k.pad ?? 40;
        r = [c.r.left - pad, c.r.top - pad, c.r.width + 2 * pad, c.r.height + 2 * pad];
      }
    }
    if (!r) return null;
    const z = clamp(Math.min(1920 / r[2], 960 / r[3]), 1, k.maxz || 3.2);
    const cx = clamp(r[0] + r[2] / 2, 960 / z, 1920 - 960 / z);
    const cy = clamp(r[1] + r[3] / 2, 480 / z, 960 - 480 / z);
    return { cx, cy, z };
  }
  function applyCam(t, scene) {
    const frame = scene.frame;
    if (!frame) return;
    const rel = t - scene.start;
    if (!cam[frame]) cam[frame] = { cx: 960, cy: 480, z: 1 };
    if (!scene._camStart) scene._camStart = { ...cam[frame] };
    let state = scene._camStart;
    let prevT = 0;
    for (const k of scene.cam || []) {
      const target = camTarget(frame, k);
      if (!target) continue;
      const dur = k.dur ?? 1.3;
      const t0 = Math.max(k.t - dur, prevT);
      if (rel >= k.t) { state = target; prevT = k.t; continue; }
      if (rel > t0) {
        const u = easeIO((rel - t0) / (k.t - t0));
        state = {
          cx: lerp(state.cx, target.cx, u),
          cy: lerp(state.cy, target.cy, u),
          z: Math.exp(lerp(Math.log(state.z), Math.log(target.z), u)),
        };
      }
      break;
    }
    cam[frame] = state;
    $("cam-" + frame).style.transform = `translate(${960 - state.cx * state.z}px,${480 - state.cy * state.z}px) scale(${state.z})`;
  }

  // ---------- pointer ----------
  const ARROW =
    '<svg width="34" height="44" viewBox="0 0 34 44"><path d="M3 2 L3 34 L11 27 L17 41 L23 38.5 L17 25 L28 25 Z" fill="#fff" stroke="#0b1114" stroke-width="2.4" stroke-linejoin="round"/></svg><div class="rip"></div>';
  for (const k of ["app"]) $("ptr-" + k).innerHTML = ARROW;

  function travelTime(a, b, k) {
    if (k.travel) return k.travel;
    if (!a) return 0.5;
    return clamp(0.45 + Math.hypot(a.x - b.x, a.y - b.y) / 1500, 0.5, 1.35);
  }
  function placePtr(frame, pos, opacity) {
    const el = $("ptr-" + frame);
    el.style.transform = `translate(${pos.x}px,${pos.y}px) scale(${1 / (cam[frame]?.z || 1)})`;
    el.style.opacity = opacity;
    ptrPos[frame] = pos;
  }
  function applyPointer(t, scene) {
    const frame = scene.frame;
    for (const k of ["app"]) if (k !== frame || !scene.pointer) $("ptr-" + k).style.opacity = 0;
    if (!frame || !scene.pointer) return;
    const rel = t - scene.start;
    if (scene._ptrStart === undefined) scene._ptrStart = ptrPos[frame] || null;
    let pos = scene._ptrStart, prevT = -1, show = !!pos;
    const kfs = scene.pointer;
    for (const k of kfs) {
      const target = centerOf(frame, k);
      if (!target) continue;
      const tt = travelTime(pos, target, k);
      const t0 = Math.max(prevT + (k.dwell ?? 0.15), k.t - tt);
      if (rel >= k.t) { pos = { x: target.x, y: target.y }; prevT = k.t; show = true; continue; }
      if (rel > t0) {
        const u = easeIO((rel - t0) / (k.t - t0));
        const a = pos || { x: target.x - 140, y: target.y + 100 };
        const dx = target.x - a.x, dy = target.y - a.y;
        const bow = Math.sin(Math.PI * u) * 0.07;
        pos = { x: lerp(a.x, target.x, u) - dy * bow, y: lerp(a.y, target.y, u) + dx * bow };
        show = true;
      }
      break;
    }
    if (pos && show) placePtr(frame, pos, scene._ptrStart ? 1 : clamp(rel / 0.3, 0, 1));
    const rip = $("ptr-" + frame).querySelector(".rip");
    let rv = 0;
    for (const k of kfs) {
      if (!k.click) continue;
      const d = rel - k.t;
      if (d >= 0 && d < 0.45) rv = Math.max(rv, 1 - d / 0.45);
    }
    rip.style.opacity = rv;
    rip.style.transform = `scale(${0.4 + (1 - rv) * 1.3})`;
  }

  // ---------- actions ----------
  function doAction(frame, a) {
    const win = FRAMES[frame]?.contentWindow;
    if (!win) return;
    try {
      if (a.do === "click") findEl(frame, a)?.click();
      else if (a.do === "set") {
        const e = findEl(frame, a);
        if (e) {
          if (e.type === "checkbox") { if (e.checked !== !!a.value) e.click(); }
          else { e.value = a.value; e.dispatchEvent(new win.Event(e.tagName === "SELECT" ? "change" : "input", { bubbles: true })); }
        }
      } else if (a.do === "hash") win.location.hash = a.value;
      else if (a.do === "scrollTo") findEl(frame, a)?.scrollIntoView({ block: a.block || "start" });
      else if (a.do === "eval") win.eval(a.js);
    } catch (e) {
      console.log("action failed", a.do, a.sel, e.message);
    }
  }
  function runActions(t, scene) {
    const rel = t - scene.start;
    (scene.actions || []).forEach((a, i) => {
      if (a.host || a.do === "scrub" || a.do === "scroll") return;
      const id = scene.id + ":" + i;
      if (rel >= a.t && !fired.has(id)) { fired.add(id); doAction(a.frame || scene.frame, a); }
    });
    (scene.pointer || []).forEach((k, i) => {
      if (!k.click || k.act === false) return;
      const id = scene.id + ":p" + i;
      if (rel >= k.t + 0.12 && !fired.has(id)) {
        fired.add(id);
        doAction(scene.frame, { do: k.do || "click", sel: k.sel, text: k.text, nth: k.nth, value: k.value });
      }
    });
    for (const a of scene.actions || []) {
      if (a.do !== "scrub" || rel < a.t) continue;
      const frame = a.frame || scene.frame;
      const el = findEl(frame, a);
      if (!el) continue;
      const u = easeIO(clamp((rel - a.t) / a.dur, 0, 1));
      const max = Number(el.max) || 1, min = Number(el.min) || 0;
      const key = scene.id + ":s:" + a.t;
      if (a.from === "cur" && !(key in memo)) memo[key] = (Number(el.value) - min) / (max - min);
      const from = a.from === "cur" ? memo[key] : a.from;
      const val = min + (max - min) * lerp(from, a.to, u);
      if (Math.abs(Number(el.value) - val) > 1e-9) {
        el.value = String(val);
        el.dispatchEvent(new (FRAMES[frame].contentWindow.Event)("input", { bubbles: true }));
      }
    }
  }
  function scrollActions(t, scene) {
    const rel = t - scene.start;
    for (const a of scene.actions || []) {
      if (a.do !== "scroll" || rel < a.t) continue;
      const frame = a.frame || scene.frame;
      const el = findEl(frame, a);
      if (!el) continue;
      const key = scene.id + ":sc:" + a.t;
      if (!(key in memo)) memo[key] = el.scrollTop;
      let to = a.y;
      if (a.toSel) { const target = findEl(frame, { sel: a.toSel, text: a.toText, nth: a.toNth }); if (target) to = el.scrollTop + target.getBoundingClientRect().top - el.getBoundingClientRect().top - (a.offset || 0); if (!(key + "to" in memo)) memo[key + "to"] = to; to = memo[key + "to"]; }
      el.scrollTop = lerp(memo[key], to, easeIO(clamp((rel - a.t) / (a.dur || 1), 0, 1)));
    }
  }
  function scrubPointer(t, scene) {
    const rel = t - scene.start;
    for (const a of scene.actions || []) {
      if (a.do !== "scrub" || rel < a.t - 0.6 || rel > a.t + a.dur + 0.5) continue;
      const frame = a.frame || scene.frame;
      const el = findEl(frame, a);
      if (!el) continue;
      const r = zoomed(el);
      const key = scene.id + ":s:" + a.t; const f0 = a.from === "cur" ? (memo[key] ?? (Number(el.value) - (Number(el.min) || 0)) / ((Number(el.max) || 1) - (Number(el.min) || 0))) : a.from; const f = lerp(f0, a.to, easeIO(clamp((rel - a.t) / a.dur, 0, 1)));
      const th = 32 * ZOOM;
      const target = { x: r.left + th / 2 + (r.width - th) * (rel < a.t ? f0 : f), y: r.top + r.height / 2 };
      if (rel < a.t) {
        // glide to the thumb before dragging
        const p = ptrPos[frame] || { x: target.x - 100, y: target.y + 90 };
        const u = easeIO(clamp((rel - (a.t - 0.6)) / 0.6, 0, 1));
        placePtr(frame, { x: lerp(p.x, target.x, u), y: lerp(p.y, target.y, u) }, 1);
      } else placePtr(frame, target, 1);
    }
  }

  // ---------- captions, badges, cards ----------
  function applyText(t, scene) {
    const rel = t - scene.start;
    let cap = null;
    for (const c of scene.caps || []) if (rel >= c.t0 && rel < c.t1) cap = c;
    const el = $("cap");
    $("band").style.opacity = scene.band === false ? 0 : 1;
    if (cap) {
      const str = text(cap.key, cap.vars ? (captures[cap.vars] || {}).vars : undefined);
      if (el.dataset.s !== str) { el.textContent = str; el.dataset.s = str; }
      el.style.opacity = Math.min(clamp((rel - cap.t0) / 0.3, 0, 1), clamp((cap.t1 - rel) / 0.3, 0, 1));
    } else el.style.opacity = 0;
    let bd = null;
    for (const b of scene.badges || []) if (rel >= b.t0 && rel < b.t1) bd = b;
    const be = $("badge");
    if (bd) {
      if (be.dataset.key !== bd.key) { be.textContent = text(bd.key, bd.vars); be.dataset.key = bd.key; }
      be.style.top = (bd.y ?? 26) + "px";
      be.style.opacity = Math.min(clamp((rel - bd.t0) / 0.25, 0, 1), clamp((bd.t1 - rel) / 0.25, 0, 1));
    } else be.style.opacity = 0;
    const ce = $("card");
    const cd = scene.card;
    if (cd) {
      if (ce.dataset.id !== scene.id) {
        ce.dataset.id = scene.id;
        ce.className = cd.kind;
        ce.innerHTML = cd.lines.map((l) => `<${l.tag}${l.cls ? ` class="${l.cls}"` : ""}>${l.html ? l.html : text(l.key)}</${l.tag}>`).join("");
      }
      const f = cd.fade ?? 0.6;
      ce.style.opacity = Math.min(clamp((rel - cd.t0) / f, 0, 1), clamp((cd.t1 - rel) / f, 0, 1));
    } else ce.style.opacity = 0;
  }

  // ---------- chat ----------
  let chatBuilt = false;
  const esc = (s) => String(s).replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" }[c]));
  const typed = (str, rel, cps) => str.slice(0, clamp(Math.floor(rel * cps), 0, str.length));
  function renderChat(t) {
    if (!chatBuilt) {
      $("chatHead").innerHTML = `<i></i>${esc(text("chat.title"))}<small>${esc(text("chat.sub"))}</small>`;
      chatBuilt = true;
    }
    const html = [];
    let comp = { text: "", caret: false, send: false };
    const ready = (id) => { const c = captures[id]; return c && c.ready && t >= c.t ? c : null; };
    for (const b of SB.chat) {
      const sc = scenes.find((s) => s.id === b.scene);
      const rel = t - (sc.start + b.t);
      if (rel < 0) continue;
      const cap = captures[b.call];
      const done = b.call ? ready(b.call) : null;
      if (b.kind === "user") {
        const str = text(b.key), cps = b.cps || 22;
        const sendAt = str.length / cps + 0.6;
        if (rel < sendAt) { comp = { text: typed(str, rel, cps), caret: true, send: rel > str.length / cps }; continue; }
        html.push(`<div class="msg user">${esc(str)}</div>`);
      } else if (b.kind === "asst") {
        const c = b.after ? ready(b.after) : null;
        if (b.after && !c) continue;
        html.push(`<div class="msg asst">${esc(typed(text(b.key, (c || {}).vars), rel, b.cps || 70))}</div>`);
      } else if (b.kind === "tool") {
        html.push(`<div class="tool"><div class="th"><b>millroom</b> · ${esc(cap ? cap.name : "")}<em>${esc(done ? text("chat.done") : text("chat.running"))}</em></div>${b.compact ? "" : `<pre>${esc(cap ? cap.argsText : "")}</pre>${cap && cap.argsNote ? `<div class="n">${esc(text("chat.shortened"))}</div>` : ""}`}</div>`);
      } else if (b.kind === "result") {
        if (done) html.push(`<div class="tool res"><div class="th"><b>${esc(text("chat.result"))}</b><em>${esc(text("chat.real"))}</em></div><table>${done.rows.map(([k, v, c]) => `<tr><td>${esc(k)}</td><td${c ? ` class="${c}"` : ""}>${esc(v)}</td></tr>`).join("")}</table></div>`);
      } else if (b.kind === "diff") {
        if (done && done.diff) html.push(`<div class="tool diff"><div class="th"><b>${esc(text(b.title || "chat.diff"))}</b><em>${esc(text("chat.real"))}</em></div><pre>${done.diff.map(([k, v]) => `<span class="${k}">${esc(v)}</span>`).join("")}</pre></div>`);
      }
    }
    const ct = $("compText");
    ct.className = comp.text ? "" : "ph";
    ct.textContent = comp.text || text("chat.placeholder");
    if (comp.caret && comp.text) { const c = document.createElement("span"); c.className = "caret"; ct.append(c); }
    $("send").className = comp.send ? "" : "off";
    const body = $("chatBody"), s = html.join("");
    if (body.dataset.h !== s) { body.innerHTML = s; body.dataset.h = s; }
    body.scrollTop = body.scrollHeight;
  }

  // ---------- public ----------
  window.__stage = {
    init(sb, strings) {
      SB = sb; STR = strings; build(sb);
      for (const f of Object.values(FRAMES)) { const d = f.contentDocument; const st = d.createElement("style"); st.textContent = "*{user-select:none!important;-webkit-user-select:none!important} ::-webkit-scrollbar{display:none}"; d.head.append(st); }
      return { total: SB.total, scenes: scenes.map((s) => ({ id: s.id, start: s.start, end: s.end })) };
    },
    setCapture(id, c) { captures[id] = c; },
    frame(t) {
      const scene = sceneAt(t);
      applyLayers(t, scene);
      applyCam(t, scene);
      runActions(t, scene);
      scrollActions(t, scene);
      applyPointer(t, scene);
      scrubPointer(t, scene);
      applyText(t, scene);
      renderChat(t);
      return scene.id;
    },
    where(frame, a) {
      const c = centerOf(frame, a);
      if (!c) return null;
      const cs = cam[frame] || { cx: 960, cy: 480, z: 1 };
      const L = layerState[frame] || { x: 0, y: 0, s: 1 };
      return { x: L.x + (960 - cs.cx * cs.z + c.x * cs.z) * L.s, y: L.y + (480 - cs.cy * cs.z + c.y * cs.z) * L.s };
    },
    eval(frame, js) { return FRAMES[frame].contentWindow.eval(js); },
  };
})();
