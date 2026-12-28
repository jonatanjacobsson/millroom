// Stop marks under a range slider: tool sections, stop marks, hover/focus info,
// previous/next stop. The slider itself is untouched: marks sit on a rail
// below it, so dragging works as before. Jumping sets the slider value and
// fires its own `input` event, exactly like a drag.
import { mergeMarks, neighbour, readout, sectionAt, KIND } from "./marks.mjs";

const CSS = `
.scrub{position:relative;flex:none;width:100%;min-width:90px;display:flex;flex-direction:column;--thumb:16px}
.scrub>input[type=range]{width:100%;flex:none}
.mrail{position:relative;height:20px;margin:0;touch-action:manipulation}
.mrail[hidden],.stopnow[hidden],.stopnav[hidden]{display:none}
.mrail .sec{position:absolute;top:2px;bottom:2px;overflow:hidden;white-space:nowrap;font:10px/16px ui-monospace,monospace;color:#8fb3b8;padding-left:20px;pointer-events:none;background:#0f2a2e;border-radius:2px}
.mrail .sec.odd{background:#173a3e}
.mrail .mk{position:absolute;top:3px;width:14px;height:14px;margin-left:-7px;padding:0;border:0;border-radius:0;background:none;min-height:0;cursor:pointer;display:flex;align-items:center;justify-content:center;font:700 9px/1 ui-monospace,monospace;color:#041012}
.mrail .mk::before{content:"";width:9px;height:9px;background:var(--mk,#ffc377);display:block;position:absolute;left:2.5px;top:2.5px}
.mrail .mk::after{content:"";position:absolute;inset:-6px -4px}
.mrail .mk>span{position:relative;z-index:1}
.mrail .mk:hover::before,.mrail .mk:focus-visible::before{outline:2px solid #fff}
.mrail .mk:focus-visible{outline:none}
.mrail .mk.multi{width:auto;min-width:14px;padding:0 3px;margin-left:-8px}
.mrail .mk.multi::before{left:0;right:0;top:1px;bottom:1px;width:auto;height:auto;border-radius:6px}
.mk-tool{--mk:#ffc377}.mk-tool::before{transform:rotate(45deg) scale(.85)}
.mk-stop{--mk:#ff6b6b}.mk-optional{--mk:#ff6b6b}.mk-optional::before{background:none!important;border:2px solid #ff6b6b}
.mk-dwell{--mk:#7fb7ff}.mk-dwell::before{border-radius:50%}
.mk-spindleOn{--mk:#62e0cf}.mk-spindleOn::before{clip-path:polygon(50% 0,100% 100%,0 100%)}
.mk-spindleOff{--mk:#62a8a0}.mk-spindleOff::before{clip-path:polygon(0 0,100% 0,50% 100%)}
.mk-end{--mk:#e6f2f2}.mk-end::before{width:4px;left:5px}
.mk-gap{--mk:#ff9e26}.mk-gap::before{width:4px;left:5px;background:repeating-linear-gradient(#ff9e26 0 3px,transparent 3px 5px)}
.mk-halt{--mk:#ff9e26}.mk-halt::before{width:6px;left:4px}
.mrail .mk.multi::before{clip-path:none;transform:none;border-radius:6px;border:0}
.mrail .mk.multi{color:#041012}
.mtip{position:absolute;bottom:24px;z-index:5;max-width:min(360px,90vw);background:#061c20;border:1px solid #20e2ed;border-radius:4px;color:#f5fbfb;font:12px/1.4 Arial,sans-serif;padding:3px 7px;pointer-events:none;white-space:pre-line}
.mtip[hidden]{display:none}
.stopnow{font:11px/14px ui-monospace,monospace;color:#ffc377;min-height:14px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
#track .scrub{order:0;flex:1 1 100%}
#track .stopnav{order:1}
#track #pose{order:2}
.stopnav{display:flex;gap:3px}
.stopnav button{padding:2px 7px;font-size:12px;min-height:0;white-space:nowrap}
`;

let styled = false;
function style() {
  if (styled || typeof document === "undefined") return;
  styled = true;
  const el = document.createElement("style");
  el.textContent = CSS;
  document.head.append(el);
}

const el = (tag, cls, text) => {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text != null) n.textContent = text;
  return n;
};

// opts.motion: also follow `motion` events (the 3D timeline sets value silently).
export function mountMarks(input, { motion = false } = {}) {
  style();
  const parent = input.parentElement;
  const scrub = el("div", "scrub");
  parent.insertBefore(scrub, input);
  scrub.append(input);
  const rail = el("div", "mrail");
  rail.hidden = true;
  const tip = el("div", "mtip");
  tip.hidden = true;
  tip.setAttribute("role", "tooltip");
  const now = el("div", "stopnow");
  now.hidden = true;
  now.setAttribute("aria-live", "polite");
  scrub.append(rail, now, tip);
  const nav = el("div", "stopnav");
  const prev = el("button", "", "‹ Stop");
  const next = el("button", "", "Stop ›");
  for (const [b, d, key] of [[prev, -1, "["], [next, 1, "]"]]) {
    b.type = "button";
    b.title = (d < 0 ? "Previous stop" : "Next stop") + " · key " + key;
    b.setAttribute("aria-label", d < 0 ? "Previous stop" : "Next stop");
    b.onclick = () => step(d);
  }
  nav.append(prev, next);
  nav.hidden = true;
  parent.insertBefore(nav, scrub.nextSibling);

  let model = { marks: [], sections: [], total: 0 };
  let t = 0;
  let tipTimer = 0;

  const jump = (pos) => {
    input.value = String(pos);
    input.dispatchEvent(new Event("input", { bubbles: true }));
    update(+input.value);
  };
  function step(dir) {
    const m = neighbour(model.marks, +input.value, dir);
    if (m) jump(m.pos);
  }
  function showTip(text, x) {
    clearTimeout(tipTimer);
    tip.textContent = text;
    tip.hidden = false;
    const w = scrub.clientWidth;
    const half = tip.offsetWidth / 2;
    tip.style.left = Math.max(0, Math.min(w - tip.offsetWidth, x - half)) + "px";
    tip.style.top = rail.offsetTop + rail.offsetHeight + 2 + "px";
    tip.style.bottom = "auto";
  }
  const hideTip = () => {
    tip.hidden = true;
  };
  const x0 = () => rail.clientWidth;
  const frac = (pos) => (model.total > 0 ? pos / model.total : 0);
  const xOf = (pos) => {
    const thumb = parseFloat(getComputedStyle(scrub).getPropertyValue("--thumb")) || 16;
    return thumb / 2 + frac(pos) * (x0() - thumb);
  };

  function render() {
    rail.replaceChildren();
    const has = model.marks.length || model.sections.length;
    rail.hidden = !has;
    const width = x0();
    nav.hidden = !model.marks.length;
    now.hidden = !model.marks.length;
    if (!has || !width) return;
    for (const s of model.sections) {
      const a = xOf(s.from);
      const b = xOf(s.to);
      if (b - a < 2) continue;
      const d = el("div", "sec" + (s.index % 2 ? " odd" : ""));
      d.style.left = a + "px";
      d.style.width = b - a + "px";
      if (s.label && b - a >= 26) d.textContent = s.label;
      rail.append(d);
    }
    const clusters = mergeMarks(model.marks, model.total, width - 16, 12);
    for (const c of clusters) {
      const b = el("button", "mk mk-" + c.kind + (c.count > 1 ? " multi" : ""));
      b.type = "button";
      b.style.left = xOf(c.pos) + "px";
      b.setAttribute("aria-label", c.text);
      b.dataset.line = c.line;
      if (c.count > 1) b.append(el("span", "", String(c.count)));
      const show = () => showTip(c.text, xOf(c.pos));
      b.onmouseenter = show;
      b.onfocus = show;
      b.onmouseleave = hideTip;
      b.onblur = hideTip;
      b.onclick = (e) => {
        e.stopPropagation();
        // Touch has no hover: keep the text up for a moment after the jump.
        jump(c.pos);
        show();
        tipTimer = setTimeout(hideTip, 3500);
      };
      rail.append(b);
    }
  }

  function update(value = +input.value) {
    t = value;
    const m = readout(model.marks, t);
    const sec = sectionAt(model.sections, t);
    now.textContent = m
      ? "Last stop · " + m + (sec?.label ? " · in " + sec.label : "")
      : model.marks.length
        ? "No stop passed yet"
        : "";
    prev.disabled = !neighbour(model.marks, t, -1);
    next.disabled = !neighbour(model.marks, t, 1);
  }

  const ro = typeof ResizeObserver === "function" ? new ResizeObserver(() => render()) : null;
  ro?.observe(scrub);
  input.addEventListener("input", () => update());
  if (motion)
    document.addEventListener("motion", (e) => {
      if (e.detail && Number.isFinite(e.detail.t)) update(e.detail.t);
    });
  input.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.key === "[" || e.key === "]") {
      e.preventDefault();
      step(e.key === "]" ? 1 : -1);
    }
  });
  document.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.altKey || e.metaKey || (e.key !== "[" && e.key !== "]")) return;
    const tg = e.target;
    if (tg !== input && (/TEXTAREA|SELECT/.test(tg.tagName) || tg.isContentEditable || (tg.tagName === "INPUT" && tg.type !== "range" && tg.type !== "checkbox"))) return;
    if (tg === input || !input.offsetParent || input.disabled) return; // the slider's own handler runs for itself
    e.preventDefault();
    step(e.key === "]" ? 1 : -1);
  });
  scrub.addEventListener("keydown", (e) => {
    if (e.key === "Escape") hideTip();
  });

  return {
    set(next_ = { marks: [], sections: [], total: 0 }) {
      model = next_;
      render();
      update();
    },
    update,
    jump,
    step,
    get count() {
      return model.marks.length;
    },
    kinds: KIND,
  };
}
