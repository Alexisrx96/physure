(() => {
  'use strict';
  const P = 'phs-st-';
  const MAX_PTS = 50000;
  const MAX_REC_MS = 15000;
  const el = (t, txt, c) =>
    typeof element === 'function'
      ? element(t, txt, c)
      : (() => {
          const n = document.createElement(t);
          if (txt != null) n.textContent = String(txt);
          if (c) n.className = c;
          return n;
        })();
  const act = (l, fn) =>
    typeof action === 'function'
      ? action(l, fn)
      : (() => {
          const b = el('button', l);
          b.type = 'button';
          b.addEventListener('click', fn);
          return b;
        })();
  const fmt = (v) => {
    if (!Number.isFinite(v)) return '—';
    if (typeof digits === 'function') return String(digits(v));
    const a = Math.abs(v);
    return a && (a >= 1e4 || a < 1e-3) ? v.toExponential(3) : Number(v.toPrecision(4)).toString();
  };

  const PALETTES = {
    navy: { name: 'Navy/Teal', bg: '#f8fafc', grid: '#dce5ee', axis: '#102a43', line: '#0d7377', err: 'rgba(13,115,119,0.22)', cur: '#102a43', ref: '#b45309', meas: '#0f766e', txt: '#102a43' },
    cb: { name: 'Colorblind (Okabe-Ito)', bg: '#ffffff', grid: '#e5e7eb', axis: '#111827', line: '#0072b2', err: 'rgba(0,114,178,0.22)', cur: '#d55e00', ref: '#cc79a7', meas: '#009e73', txt: '#111827' },
    hc: { name: 'High Contrast', bg: '#ffffff', grid: '#cbd5e1', axis: '#000000', line: '#003f5c', err: 'rgba(0,63,92,0.25)', cur: '#bc5090', ref: '#ffa600', meas: '#2f4b7c', txt: '#000000' }
  };

  const extractUnit = (label) => {
    const s = String(label || '').trim();
    const m = s.match(/[\[(]([^\]()]+)[\])]\s*$/);
    return (m ? m[1] : s).trim().toLowerCase();
  };

  const parsePoints = (raw) => {
    const out = [];
    if (!raw || typeof raw !== 'string') return out;
    const rows = raw.trim().split(/\s+/);
    const lim = Math.min(rows.length, MAX_PTS);
    for (let i = 0; i < lim; i++) {
      const c = rows[i].split(',');
      if (c.length < 2) continue;
      const x = Number(c[0]), y = Number(c[1]);
      if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
      const ux = c.length > 2 && Number.isFinite(Number(c[2])) ? Math.abs(Number(c[2])) : 0;
      const uy = c.length > 3 && Number.isFinite(Number(c[3])) ? Math.abs(Number(c[3])) : 0;
      out.push({ x, y, ux, uy });
    }
    out.sort((a, b) => a.x - b.x);
    return out;
  };

  const discoverCurves = () => {
    const figs = document.querySelectorAll('figure.latex-figure');
    const list = [];
    figs.forEach((fig, idx) => {
      const svg = fig.querySelector('svg.curve[data-points]');
      if (!svg) return;
      const pts = parsePoints(svg.getAttribute('data-points'));
      if (!pts.length) return;
      const cap = fig.querySelector('figcaption span');
      const title = (cap && cap.textContent ? cap.textContent.trim() : '') || `Figure ${idx + 1}`;
      const xl = (svg.dataset && svg.dataset.x ? svg.dataset.x : 'x').slice(0, 64);
      const yl = (svg.dataset && svg.dataset.y ? svg.dataset.y : 'y').slice(0, 64);
      let xMin = Infinity, xMax = -Infinity, yMin = Infinity, yMax = -Infinity;
      for (let i = 0; i < pts.length; i++) {
        const p = pts[i];
        if (p.x - p.ux < xMin) xMin = p.x - p.ux;
        if (p.x + p.ux > xMax) xMax = p.x + p.ux;
        if (p.y - p.uy < yMin) yMin = p.y - p.uy;
        if (p.y + p.uy > yMax) yMax = p.y + p.uy;
      }
      if (xMin === xMax) { xMin -= 1; xMax += 1; }
      if (yMin === yMax) { yMin -= 1; yMax += 1; }
      list.push({ id: idx, title: title.slice(0, 96), xl, yl, xUnit: extractUnit(xl), pts, bounds: { xMin, xMax, yMin, yMax } });
    });
    return list;
  };

  const subsampleMinMax = (pts, x0, x1, maxBins) => {
    const bins = Math.max(16, Math.min(2000, Math.floor(maxBins)));
    let lo = 0, hi = pts.length - 1;
    while (lo < hi && pts[lo].x < x0) lo++;
    while (hi > lo && pts[hi].x > x1) hi--;
    lo = Math.max(0, lo - 1);
    hi = Math.min(pts.length - 1, hi + 1);
    const count = hi - lo + 1;
    if (count <= bins * 2) return pts.slice(lo, hi + 1);
    const span = x1 - x0 || 1;
    const out = [];
    for (let b = 0; b < bins; b++) {
      const bx0 = x0 + (b / bins) * span;
      const bx1 = x0 + ((b + 1) / bins) * span;
      let minP = null, maxP = null;
      while (lo <= hi && pts[lo].x < bx0) lo++;
      let j = lo;
      while (j <= hi && pts[j].x <= bx1) {
        const p = pts[j];
        if (!minP || p.y < minP.y) minP = p;
        if (!maxP || p.y > maxP.y) maxP = p;
        j++;
      }
      lo = j;
      if (minP && maxP) {
        if (minP === maxP) out.push(minP);
        else if (minP.x <= maxP.x) { out.push(minP, maxP); }
        else { out.push(maxP, minP); }
      }
    }
    return out;
  };

  const interpY = (pts, x) => {
    if (!pts.length) return null;
    if (x <= pts[0].x) return pts[0];
    const last = pts[pts.length - 1];
    if (x >= last.x) return last;
    let l = 0, r = pts.length - 1;
    while (l + 1 < r) {
      const m = (l + r) >> 1;
      if (pts[m].x <= x) l = m; else r = m;
    }
    const a = pts[l], b = pts[r];
    const t = b.x === a.x ? 0 : (x - a.x) / (b.x - a.x);
    return { x, y: a.y + t * (b.y - a.y), ux: a.ux + t * (b.ux - a.ux), uy: a.uy + t * (b.uy - a.uy) };
  };

  const init = () => {
    const curves = discoverCurves();
    const nav = document.querySelector('nav') || document.querySelector('#overview') || document.body;
    const openBtn = act('Studio', () => openStudio());
    openBtn.className = `${P}open`;
    openBtn.setAttribute('aria-label', 'Open visual analysis studio');
    nav.appendChild(openBtn);

    const dlg = el('dialog', '', `${P}dlg`);
    dlg.setAttribute('aria-label', 'Physure Visual Studio');
    document.body.appendChild(dlg);

    const state = {
      pal: 'navy',
      layout: 'h',
      dock: 'float',
      linked: true,
      mode: 'pan',
      playing: false,
      speed: 1,
      playT: 0,
      split: 0.5,
      panes: [
        { ci: 0, view: null, curX: null, refs: [], meas: null },
        { ci: curves.length > 1 ? 1 : 0, view: null, curX: null, refs: [], meas: null }
      ],
      rec: null,
      recChunks: [],
      recTimer: null,
      raf: 0,
      lastTs: 0
    };

    const resetView = (p) => {
      const c = curves[p.ci];
      if (!c) { p.view = { xMin: 0, xMax: 1, yMin: 0, yMax: 1 }; return; }
      const dx = (c.bounds.xMax - c.bounds.xMin) * 0.04;
      const dy = (c.bounds.yMax - c.bounds.yMin) * 0.08;
      p.view = { xMin: c.bounds.xMin - dx, xMax: c.bounds.xMax + dx, yMin: c.bounds.yMin - dy, yMax: c.bounds.yMax + dy };
    };
    state.panes.forEach(resetView);

    const sameXUnit = () => {
      const a = curves[state.panes[0].ci], b = curves[state.panes[1].ci];
      return Boolean(a && b && a.xUnit && a.xUnit === b.xUnit);
    };

    const hdr = el('header', '', `${P}hdr`);
    const titleEl = el('strong', 'Studio', `${P}title`);
    const bar = el('div', '', `${P}bar`);

    const mkSel = (opts, val, label, onCh) => {
      const s = el('select', '', `${P}sel`);
      s.setAttribute('aria-label', label);
      opts.forEach(([k, v]) => {
        const o = el('option', v);
        o.value = k;
        if (k === val) o.selected = true;
        s.appendChild(o);
      });
      s.addEventListener('change', () => onCh(s.value));
      return s;
    };

    const palSel = mkSel(Object.keys(PALETTES).map((k) => [k, PALETTES[k].name]), state.pal, 'Color palette', (v) => { state.pal = v; drawAll(); });
    const modeSel = mkSel([['pan', 'Pan/Zoom'], ['ref', 'Add Marker'], ['meas', 'Measure']], state.mode, 'Interaction mode', (v) => { state.mode = v; });
    const dockSel = mkSel([['float', 'Floating'], ['bottom', 'Dock Bottom'], ['right', 'Dock Right']], state.dock, 'Dock position', (v) => {
      state.dock = v;
      dlg.dataset.dock = v;
      resizeCanvases();
    });
    const speedSel = mkSel([['0.5', '0.5x'], ['1', '1x'], ['2', '2x'], ['4', '4x']], '1', 'Playback speed', (v) => { state.speed = Number(v) || 1; });

    const btnSplit = act('Split: H', () => {
      state.layout = state.layout === 'h' ? 'v' : 'h';
      btnSplit.textContent = state.layout === 'h' ? 'Split: H' : 'Split: V';
      ws.dataset.layout = state.layout;
      applySplit();
      resizeCanvases();
    });
    const btnSwap = act('Swap', () => {
      const t = state.panes[0];
      state.panes[0] = state.panes[1];
      state.panes[1] = t;
      syncSelectors();
      drawAll();
    });
    const btnLink = act('Link: On', () => {
      state.linked = !state.linked;
      btnLink.textContent = state.linked ? 'Link: On' : 'Link: Off';
      drawAll();
    });
    const btnPlay = act('Play', () => togglePlay());
    const btnReset = act('Reset', () => {
      state.panes.forEach((p) => { resetView(p); p.refs = []; p.meas = null; p.curX = null; });
      drawAll();
    });
    const btnPng = act('PNG', () => exportPng());
    const btnWebm = act('Rec WebM', () => toggleRecord());
    const btnClose = act('Close', () => closeStudio());
    btnClose.className = `${P}close`;

    [palSel, modeSel, dockSel, btnSplit, btnSwap, btnLink, btnPlay, speedSel, btnReset, btnPng, btnWebm, btnClose].forEach((n) => bar.appendChild(n));
    hdr.append(titleEl, bar);

    const status = el('div', '', `${P}status`);
    status.setAttribute('role', 'status');
    status.setAttribute('aria-live', 'polite');

    const ws = el('div', '', `${P}ws`);
    ws.dataset.layout = state.layout;

    const paneEls = [];
    const buildPane = (idx) => {
      const wrap = el('section', '', `${P}pane`);
      const top = el('div', '', `${P}ptop`);
      const sel = el('select', '', `${P}sel`);
      sel.setAttribute('aria-label', `Pane ${idx + 1} curve`);
      curves.forEach((c, i) => {
        const o = el('option', `${c.title} (${c.xl} vs ${c.yl})`);
        o.value = String(i);
        sel.appendChild(o);
      });
      sel.addEventListener('change', () => {
        const p = state.panes[idx];
        p.ci = Number(sel.value) || 0;
        p.refs = [];
        p.meas = null;
        resetView(p);
        drawAll();
      });
      const readout = el('span', '', `${P}read`);
      const zIn = act('+', () => zoomPane(idx, 0.75));
      const zOut = act('−', () => zoomPane(idx, 1.33));
      top.append(sel, zIn, zOut, readout);

      const cWrap = el('div', '', `${P}cwrap`);
      const cv = el('canvas', '', `${P}cv`);
      cv.tabIndex = 0;
      cv.setAttribute('aria-label', `Plot pane ${idx + 1}`);
      cWrap.appendChild(cv);
      wrap.append(top, cWrap);
      return { wrap, sel, readout, cWrap, cv, ctx: cv.getContext('2d') };
    };

    const divider = el('div', '', `${P}div`);
    divider.setAttribute('role', 'separator');
    divider.setAttribute('aria-label', 'Resize panes');
    divider.tabIndex = 0;

    paneEls.push(buildPane(0), buildPane(1));
    ws.append(paneEls[0].wrap, divider, paneEls[1].wrap);

    if (!curves.length) {
      status.textContent = 'No svg.curve[data-points] plots found in report.';
    }
    dlg.append(hdr, ws, status);

    const syncSelectors = () => {
      paneEls.forEach((pe, i) => { pe.sel.value = String(state.panes[i].ci); });
    };
    syncSelectors();

    const applySplit = () => {
      const pct = Math.max(20, Math.min(80, Math.round(state.split * 100)));
      paneEls[0].wrap.style.flex = `0 0 ${pct}%`;
      paneEls[1].wrap.style.flex = `1 1 ${100 - pct}%`;
    };
    applySplit();

    let draggingDiv = false;
    divider.addEventListener('pointerdown', (e) => { draggingDiv = true; divider.setPointerCapture(e.pointerId); });
    divider.addEventListener('pointermove', (e) => {
      if (!draggingDiv) return;
      const r = ws.getBoundingClientRect();
      state.split = state.layout === 'h' ? (e.clientX - r.left) / (r.width || 1) : (e.clientY - r.top) / (r.height || 1);
      applySplit();
      resizeCanvases();
    });
    divider.addEventListener('pointerup', () => { draggingDiv = false; });

    const PAD = { l: 56, r: 16, t: 16, b: 36 };
    const toPx = (v, x, y, w, h) => ({
      px: PAD.l + ((x - v.xMin) / (v.xMax - v.xMin || 1)) * (w - PAD.l - PAD.r),
      py: h - PAD.b - ((y - v.yMin) / (v.yMax - v.yMin || 1)) * (h - PAD.t - PAD.b)
    });
    const toData = (v, px, py, w, h) => ({
      x: v.xMin + ((px - PAD.l) / (w - PAD.l - PAD.r || 1)) * (v.xMax - v.xMin),
      y: v.yMin + ((h - PAD.b - py) / (h - PAD.t - PAD.b || 1)) * (v.yMax - v.yMin)
    });

    const zoomPane = (idx, factor, cxFrac = 0.5, cyFrac = 0.5) => {
      const apply = (p) => {
        const v = p.view;
        const cx = v.xMin + cxFrac * (v.xMax - v.xMin);
        const cy = v.yMin + cyFrac * (v.yMax - v.yMin);
        const nx = (v.xMax - v.xMin) * factor;
        const ny = (v.yMax - v.yMin) * factor;
        v.xMin = cx - cxFrac * nx; v.xMax = v.xMin + nx;
        v.yMin = cy - cyFrac * ny; v.yMax = v.yMin + ny;
      };
      apply(state.panes[idx]);
      if (state.linked && sameXUnit()) {
        const other = state.panes[1 - idx];
        other.view.xMin = state.panes[idx].view.xMin;
        other.view.xMax = state.panes[idx].view.xMax;
      }
      drawAll();
    };

    const drawPane = (ctx, w, h, idx) => {
      const pal = PALETTES[state.pal] || PALETTES.navy;
      ctx.fillStyle = pal.bg;
      ctx.fillRect(0, 0, w, h);
      const p = state.panes[idx];
      const c = curves[p.ci];
      if (!c) {
        ctx.fillStyle = pal.txt;
        ctx.font = '13px sans-serif';
        ctx.fillText('No curve selected', 20, 30);
        return;
      }
      const v = p.view;
      const pw = Math.max(10, w - PAD.l - PAD.r);
      const ph = Math.max(10, h - PAD.t - PAD.b);

      ctx.strokeStyle = pal.grid;
      ctx.lineWidth = 1;
      ctx.font = '11px monospace';
      ctx.fillStyle = pal.txt;
      const ticks = 5;
      for (let i = 0; i <= ticks; i++) {
        const fx = i / ticks;
        const gx = PAD.l + fx * pw;
        const gy = PAD.t + fx * ph;
        ctx.beginPath(); ctx.moveTo(gx, PAD.t); ctx.lineTo(gx, h - PAD.b); ctx.stroke();
        ctx.beginPath(); ctx.moveTo(PAD.l, gy); ctx.lineTo(w - PAD.r, gy); ctx.stroke();
        ctx.textAlign = 'center';
        ctx.fillText(fmt(v.xMin + fx * (v.xMax - v.xMin)), gx, h - PAD.b + 14);
        ctx.textAlign = 'right';
        ctx.fillText(fmt(v.yMax - fx * (v.yMax - v.yMin)), PAD.l - 6, gy + 4);
      }

      ctx.strokeStyle = pal.axis;
      ctx.strokeRect(PAD.l, PAD.t, pw, ph);
      ctx.textAlign = 'center';
      ctx.fillText(c.xl, PAD.l + pw / 2, h - 6);
      ctx.save();
      ctx.translate(14, PAD.t + ph / 2);
      ctx.rotate(-Math.PI / 2);
      ctx.fillText(c.yl, 0, 0);
      ctx.restore();

      const pts = subsampleMinMax(c.pts, v.xMin, v.xMax, pw);
      ctx.save();
      ctx.beginPath();
      ctx.rect(PAD.l, PAD.t, pw, ph);
      ctx.clip();

      ctx.strokeStyle = pal.err;
      ctx.lineWidth = 1;
      for (let i = 0; i < pts.length; i++) {
        const pt = pts[i];
        if (!pt.uy && !pt.ux) continue;
        const a = toPx(v, pt.x, pt.y - pt.uy, w, h);
        const b = toPx(v, pt.x, pt.y + pt.uy, w, h);
        ctx.beginPath(); ctx.moveTo(a.px, a.py); ctx.lineTo(b.px, b.py); ctx.stroke();
      }

      ctx.strokeStyle = pal.line;
      ctx.lineWidth = 2;
      ctx.beginPath();
      for (let i = 0; i < pts.length; i++) {
        const q = toPx(v, pts[i].x, pts[i].y, w, h);
        if (i === 0) ctx.moveTo(q.px, q.py); else ctx.lineTo(q.px, q.py);
      }
      ctx.stroke();

      ctx.strokeStyle = pal.ref;
      ctx.setLineDash([4, 3]);
      p.refs.forEach((rx) => {
        const q = toPx(v, rx, 0, w, h);
        ctx.beginPath(); ctx.moveTo(q.px, PAD.t); ctx.lineTo(q.px, h - PAD.b); ctx.stroke();
      });
      ctx.setLineDash([]);

      if (p.meas && p.meas.x1 != null) {
        const a = toPx(v, p.meas.x0, p.meas.y0, w, h);
        const b = toPx(v, p.meas.x1, p.meas.y1, w, h);
        ctx.strokeStyle = pal.meas;
        ctx.lineWidth = 1.5;
        ctx.beginPath(); ctx.moveTo(a.px, a.py); ctx.lineTo(b.px, b.py); ctx.stroke();
      }

      if (p.curX != null) {
        const hit = interpY(c.pts, p.curX);
        if (hit) {
          const q = toPx(v, hit.x, hit.y, w, h);
          ctx.strokeStyle = pal.cur;
          ctx.lineWidth = 1;
          ctx.setLineDash([2, 2]);
          ctx.beginPath(); ctx.moveTo(q.px, PAD.t); ctx.lineTo(q.px, h - PAD.b); ctx.stroke();
          ctx.beginPath(); ctx.moveTo(PAD.l, q.py); ctx.lineTo(w - PAD.r, q.py); ctx.stroke();
          ctx.setLineDash([]);
          ctx.fillStyle = pal.cur;
          ctx.beginPath(); ctx.arc(q.px, q.py, 4, 0, Math.PI * 2); ctx.fill();
          paneEls[idx].readout.textContent = `x=${fmt(hit.x)} y=${fmt(hit.y)}`;
        }
      } else {
        paneEls[idx].readout.textContent = `${c.pts.length} pts`;
      }
      ctx.restore();
    };

    const drawAll = () => {
      paneEls.forEach((pe, i) => {
        const dpr = Math.min(2, window.devicePixelRatio || 1);
        const w = pe.cv.width / dpr, h = pe.cv.height / dpr;
        pe.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        drawPane(pe.ctx, w, h, i);
      });
      const shared = sameXUnit();
      const m0 = state.panes[0].meas || state.panes[1].meas;
      let msg = shared ? 'Shared X unit: crosshairs & X-zoom synced.' : 'Different X units: independent X axes.';
      if (m0 && m0.x1 != null) {
        const dx = m0.x1 - m0.x0, dy = m0.y1 - m0.y0;
        msg += ` | Δx=${fmt(dx)}, Δy=${fmt(dy)}, slope=${dx ? fmt(dy / dx) : '∞'}`;
      }
      status.textContent = msg;
    };

    const resizeCanvases = () => {
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      paneEls.forEach((pe) => {
        const r = pe.cWrap.getBoundingClientRect();
        const w = Math.max(120, Math.floor(r.width));
        const h = Math.max(120, Math.floor(r.height));
        pe.cv.width = Math.floor(w * dpr);
        pe.cv.height = Math.floor(h * dpr);
      });
      drawAll();
    };

    paneEls.forEach((pe, idx) => {
      let drag = null;
      pe.cv.addEventListener('wheel', (e) => {
        e.preventDefault();
        const r = pe.cv.getBoundingClientRect();
        const fx = Math.max(0, Math.min(1, (e.clientX - r.left - PAD.l) / (r.width - PAD.l - PAD.r || 1)));
        const fy = Math.max(0, Math.min(1, 1 - (e.clientY - r.top - PAD.t) / (r.height - PAD.t - PAD.b || 1)));
        zoomPane(idx, e.deltaY > 0 ? 1.15 : 0.87, fx, fy);
      }, { passive: false });

      pe.cv.addEventListener('pointerdown', (e) => {
        const r = pe.cv.getBoundingClientRect();
        const p = state.panes[idx];
        const d = toData(p.view, e.clientX - r.left, e.clientY - r.top, r.width, r.height);
        if (state.mode === 'ref') {
          p.refs.push(d.x);
          if (p.refs.length > 16) p.refs.shift();
          if (state.linked && sameXUnit()) state.panes[1 - idx].refs.push(d.x);
          drawAll();
          return;
        }
        pe.cv.setPointerCapture(e.pointerId);
        if (state.mode === 'meas') {
          p.meas = { x0: d.x, y0: d.y, x1: d.x, y1: d.y };
          drag = { type: 'meas' };
        } else {
          drag = { type: 'pan', sx: e.clientX, sy: e.clientY, v: { ...p.view } };
        }
      });

      pe.cv.addEventListener('pointermove', (e) => {
        const r = pe.cv.getBoundingClientRect();
        const p = state.panes[idx];
        const d = toData(p.view, e.clientX - r.left, e.clientY - r.top, r.width, r.height);
        p.curX = d.x;
        if (state.linked && sameXUnit()) state.panes[1 - idx].curX = d.x;
        if (drag && drag.type === 'pan') {
          const dx = ((e.clientX - drag.sx) / (r.width - PAD.l - PAD.r || 1)) * (drag.v.xMax - drag.v.xMin);
          const dy = ((e.clientY - drag.sy) / (r.height - PAD.t - PAD.b || 1)) * (drag.v.yMax - drag.v.yMin);
          p.view.xMin = drag.v.xMin - dx; p.view.xMax = drag.v.xMax - dx;
          p.view.yMin = drag.v.yMin + dy; p.view.yMax = drag.v.yMax + dy;
          if (state.linked && sameXUnit()) {
            state.panes[1 - idx].view.xMin = p.view.xMin;
            state.panes[1 - idx].view.xMax = p.view.xMax;
          }
        } else if (drag && drag.type === 'meas' && p.meas) {
          p.meas.x1 = d.x; p.meas.y1 = d.y;
        }
        drawAll();
      });

      pe.cv.addEventListener('pointerup', () => { drag = null; });
    });

    const stepPlay = (ts) => {
      if (!state.playing) return;
      if (!state.lastTs) state.lastTs = ts;
      const dt = Math.min(0.1, (ts - state.lastTs) / 1000);
      state.lastTs = ts;
      state.playT = (state.playT + dt * 0.15 * state.speed) % 1;
      const c0 = curves[state.panes[0].ci];
      if (c0) {
        const x = state.panes[0].view.xMin + state.playT * (state.panes[0].view.xMax - state.panes[0].view.xMin);
        state.panes[0].curX = x;
        if (state.linked && sameXUnit()) state.panes[1].curX = x;
        else {
          const v1 = state.panes[1].view;
          state.panes[1].curX = v1.xMin + state.playT * (v1.xMax - v1.xMin);
        }
      }
      drawAll();
      if (state.rec && state.recCanvas) renderComposite(state.recCanvas);
      state.raf = requestAnimationFrame(stepPlay);
    };

    const togglePlay = () => {
      state.playing = !state.playing;
      btnPlay.textContent = state.playing ? 'Pause' : 'Play';
      state.lastTs = 0;
      if (state.playing) state.raf = requestAnimationFrame(stepPlay);
      else cancelAnimationFrame(state.raf);
    };

    const renderComposite = (outCv) => {
      const w0 = paneEls[0].cv.width, h0 = paneEls[0].cv.height;
      const w1 = paneEls[1].cv.width, h1 = paneEls[1].cv.height;
      if (state.layout === 'h') {
        outCv.width = w0 + w1; outCv.height = Math.max(h0, h1);
        const ctx = outCv.getContext('2d');
        ctx.drawImage(paneEls[0].cv, 0, 0);
        ctx.drawImage(paneEls[1].cv, w0, 0);
      } else {
        outCv.width = Math.max(w0, w1); outCv.height = h0 + h1;
        const ctx = outCv.getContext('2d');
        ctx.drawImage(paneEls[0].cv, 0, 0);
        ctx.drawImage(paneEls[1].cv, 0, h0);
      }
    };

    const dlBlob = (blob, name) => {
      const u = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = u; a.download = name;
      a.click();
      setTimeout(() => URL.revokeObjectURL(u), 1000);
    };

    const exportPng = () => {
      const c = document.createElement('canvas');
      renderComposite(c);
      c.toBlob((b) => { if (b) dlBlob(b, 'studio-frame.png'); }, 'image/png');
    };

    const stopRecord = () => {
      clearTimeout(state.recTimer);
      if (state.rec && state.rec.state !== 'inactive') state.rec.stop();
      btnWebm.textContent = 'Rec WebM';
    };

    const toggleRecord = () => {
      if (state.rec && state.rec.state === 'recording') { stopRecord(); return; }
      if (typeof MediaRecorder === 'undefined') { status.textContent = 'MediaRecorder unsupported in this browser.'; return; }
      const c = document.createElement('canvas');
      renderComposite(c);
      state.recCanvas = c;
      const stream = c.captureStream(30);
      const mime = MediaRecorder.isTypeSupported('video/webm;codecs=vp9') ? 'video/webm;codecs=vp9' : 'video/webm';
      state.recChunks = [];
      state.rec = new MediaRecorder(stream, { mimeType: mime });
      state.rec.ondataavailable = (e) => { if (e.data && e.data.size) state.recChunks.push(e.data); };
      state.rec.onstop = () => {
        dlBlob(new Blob(state.recChunks, { type: 'video/webm' }), 'studio-animation.webm');
        state.rec = null;
      };
      state.rec.start();
      if (!state.playing) togglePlay();
      btnWebm.textContent = 'Stop Rec';
      state.recTimer = setTimeout(stopRecord, MAX_REC_MS);
    };

    const openStudio = () => {
      if (!dlg.open) dlg.showModal();
      resizeCanvases();
    };
    const closeStudio = () => {
      if (state.playing) togglePlay();
      stopRecord();
      if (dlg.open) dlg.close();
    };

    if (run && run.openStudio && !run.pdf && !run.bundle) openStudio();

    dlg.addEventListener('cancel', () => closeStudio());
    window.addEventListener('resize', () => { if (dlg.open) resizeCanvases(); });
  };

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
