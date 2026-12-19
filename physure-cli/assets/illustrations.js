(() => {
  'use strict';

  const MAX_DIAGRAMS = 24;
  const MAX_SOURCE_LEN = 200000;
  const MAX_LINES = 5000;
  const MU0 = 4e-7 * Math.PI;

  const hasFn = (fn) => typeof fn === 'function';
  const el = (tag, text, cls) => {
    if (hasFn(typeof element !== 'undefined' ? element : null)) {
      return element(tag, text, cls);
    }
    const n = document.createElement(tag);
    if (text != null) n.textContent = String(text);
    if (cls) n.className = cls;
    return n;
  };
  const svgEl = (tag, attrs) => {
    if (hasFn(typeof graphic !== 'undefined' ? graphic : null)) {
      return graphic(tag, attrs || {});
    }
    const n = document.createElementNS('http://www.w3.org/2000/svg', tag);
    if (attrs) {
      for (const [k, v] of Object.entries(attrs)) {
        if (v != null) n.setAttribute(k, String(v));
      }
    }
    return n;
  };
  const fmt = (num) => {
    if (!Number.isFinite(num)) return 'NaN';
    if (hasFn(typeof digits !== 'undefined' ? digits : null)) {
      try { return String(digits(num)); } catch (_) {}
    }
    const a = Math.abs(num);
    if (a === 0) return '0';
    if (a >= 1e4 || a < 1e-3) return num.toExponential(3);
    return Number(num.toPrecision(4)).toString();
  };

  const UNIT_TABLE = {
    '': { d: 'dimless', k: 1 }, '1': { d: 'dimless', k: 1 }, 'dimless': { d: 'dimless', k: 1 },
    'mm': { d: 'length', k: 1e-3 }, 'cm': { d: 'length', k: 1e-2 }, 'm': { d: 'length', k: 1 },
    'km': { d: 'length', k: 1e3 }, 'au': { d: 'length', k: 1.495978707e11 },
    'g': { d: 'mass', k: 1e-3 }, 'kg': { d: 'mass', k: 1 },
    's': { d: 'time', k: 1 }, 'ms': { d: 'time', k: 1e-3 },
    'deg': { d: 'angle', k: Math.PI / 180 }, '°': { d: 'angle', k: Math.PI / 180 }, 'rad': { d: 'angle', k: 1 },
    'm/s': { d: 'speed', k: 1 }, 'km/h': { d: 'speed', k: 1 / 3.6 },
    'm/s^2': { d: 'accel', k: 1 }, 'm/s2': { d: 'accel', k: 1 }, 'm/s²': { d: 'accel', k: 1 },
    'N': { d: 'force', k: 1 }, 'kN': { d: 'force', k: 1e3 }, 'MN': { d: 'force', k: 1e6 }, 'mN': { d: 'force', k: 1e-3 },
    'V': { d: 'voltage', k: 1 }, 'mV': { d: 'voltage', k: 1e-3 }, 'kV': { d: 'voltage', k: 1e3 }, 'MV': { d: 'voltage', k: 1e6 },
    'A': { d: 'current', k: 1 }, 'mA': { d: 'current', k: 1e-3 }, 'kA': { d: 'current', k: 1e3 },
    'ohm': { d: 'resistance', k: 1 }, 'Ω': { d: 'resistance', k: 1 },
    'kohm': { d: 'resistance', k: 1e3 }, 'kΩ': { d: 'resistance', k: 1e3 },
    'Pa': { d: 'pressure', k: 1 }, 'kPa': { d: 'pressure', k: 1e3 }, 'MPa': { d: 'pressure', k: 1e6 }, 'mPa': { d: 'pressure', k: 1e-3 },
    'bar': { d: 'pressure', k: 1e5 }, 'atm': { d: 'pressure', k: 101325 },
    'm^3': { d: 'volume', k: 1 }, 'm3': { d: 'volume', k: 1 }, 'm³': { d: 'volume', k: 1 },
    'L': { d: 'volume', k: 1e-3 }, 'l': { d: 'volume', k: 1e-3 }, 'mL': { d: 'volume', k: 1e-6 }, 'ml': { d: 'volume', k: 1e-6 },
    'kg/m^3': { d: 'density', k: 1 }, 'kg/m3': { d: 'density', k: 1 }, 'kg/m³': { d: 'density', k: 1 },
    'g/cm^3': { d: 'density', k: 1e3 }, 'g/cm3': { d: 'density', k: 1e3 },
    'N/m': { d: 'stiffness', k: 1 }, 'kN/m': { d: 'stiffness', k: 1e3 },
    'N*s/m': { d: 'damping', k: 1 }, 'N·s/m': { d: 'damping', k: 1 }, 'kg/s': { d: 'damping', k: 1 }
  };

  function normUnit(u) {
    return String(u == null ? '' : u).trim().replace(/\s+/g, '');
  }

  function convertVar(v, expectedDim) {
    const raw = v.value;
    const val = (typeof raw === 'number' || (typeof raw === 'string' && raw.trim() !== '')) ? Number(raw) : NaN;
    if (!Number.isFinite(val)) return { error: `${v.name} has non-finite value` };
    const key = normUnit(v.unit);
    const info = Object.prototype.hasOwnProperty.call(UNIT_TABLE, key) ? UNIT_TABLE[key] : null;
    if (!info) return { error: `${v.name} has unrecognized unit "${v.unit || ''}"` };
    if (info.d !== expectedDim) {
      return { error: `${v.name} expects ${expectedDim}, got "${v.unit || 'dimensionless'}" (${info.d})` };
    }
    return { si: val * info.k, raw: val, unit: v.unit || '', scale: info.k };
  }

  function buildVarIndex() {
    const map = new Map();
    const dupes = new Set();
    const add = (item) => {
      if (!item || typeof item.name !== 'string') return;
      const name = item.name.trim();
      if (!name) return;
      if (map.has(name)) {
        dupes.add(name);
      } else {
        map.set(name, {
          name,
          value: item.value,
          unit: item.unit || '',
          line: item.line
        });
      }
    };
    const r = typeof run !== 'undefined' && run ? run : {};
    if (Array.isArray(r.results)) r.results.forEach(add);
    if (Array.isArray(r.ambiguous)) r.ambiguous.forEach((nm) => {
      if (typeof nm === 'string' && nm.trim()) dupes.add(nm.trim());
    });
    return { map, dupes };
  }

  function getSourceText() {
    const link = document.querySelector('#source a[download]');
    if (!link || typeof link.href !== 'string') return '';
    const idx = link.href.indexOf(',');
    if (idx < 0) return '';
    const b64 = link.href.slice(idx + 1);
    if (!b64 || b64.length > MAX_SOURCE_LEN * 2) return '';
    try {
      const text = hasFn(typeof decode64 !== 'undefined' ? decode64 : null)
        ? decode64(b64)
        : atob(b64);
      return String(text || '').slice(0, MAX_SOURCE_LEN);
    } catch (_) {
      return '';
    }
  }

  function parseDirectives(src) {
    const lines = src.split(/\r?\n/, MAX_LINES);
    const out = [];
    const re = /^\s*#\s*@diagram\s*:\s*([a-z0-9-]+)(?:\s+(.*))?$/i;
    for (let i = 0; i < lines.length && out.length < MAX_DIAGRAMS; i++) {
      const m = re.exec(lines[i]);
      if (!m) continue;
      const kind = m[1].toLowerCase();
      const vars = (m[2] || '').trim().split(/\s+/).filter(Boolean).slice(0, 12);
      out.push({ line: i + 1, kind, vars });
    }
    return out;
  }

  function resolveVars(names, spec, index) {
    const reqCount = spec.filter((s) => !s.opt).length;
    if (names.length < reqCount || names.length > spec.length) {
      return { error: `Expected ${reqCount}${spec.length > reqCount ? '–' + spec.length : ''} variables (${spec.map((s) => s.label).join(', ')}), got ${names.length}` };
    }
    const resolved = {};
    for (let i = 0; i < names.length; i++) {
      const nm = names[i];
      if (index.dupes.has(nm)) return { error: `Ambiguous variable "${nm}" (defined multiple times)` };
      const v = index.map.get(nm);
      if (!v) return { error: `Missing variable "${nm}"` };
      const conv = convertVar(v, spec[i].dim);
      if (conv.error) return { error: conv.error };
      if (spec[i].pos && !(conv.si > 0)) return { error: `${nm} must be > 0` };
      if (spec[i].nonneg && conv.si < 0) return { error: `${nm} must be >= 0` };
      resolved[spec[i].key] = { ...conv, name: nm };
    }
    return { data: resolved };
  }

  function addSvgText(parent, x, y, text, attrs) {
    const t = svgEl('text', Object.assign({ x, y, class: 'sci-diag-label' }, attrs || {}));
    t.textContent = String(text);
    parent.appendChild(t);
    return t;
  }

  function createSvg(w, h, titleText) {
    const svg = svgEl('svg', {
      viewBox: `0 0 ${w} ${h}`,
      class: 'sci-diag-svg',
      role: 'img',
      'aria-label': titleText
    });
    const title = svgEl('title');
    title.textContent = titleText;
    svg.appendChild(title);

    const defs = svgEl('defs');
    const mkArrow = (id, cls) => {
      const m = svgEl('marker', {
        id, viewBox: '0 0 10 10', refX: '8', refY: '5',
        markerWidth: '6', markerHeight: '6', orient: 'auto-start-reverse'
      });
      m.appendChild(svgEl('path', { d: 'M 0 1.5 L 9 5 L 0 8.5 z', class: cls }));
      defs.appendChild(m);
    };
    mkArrow('sci-arr-navy', 'sci-diag-arrow-navy');
    mkArrow('sci-arr-teal', 'sci-diag-arrow-teal');
    mkArrow('sci-arr-muted', 'sci-diag-arrow-muted');
    svg.appendChild(defs);
    return svg;
  }

  function drawFreeBody(d) {
    const W = 560, H = 300;
    const svg = createSvg(W, H, 'Free-body force vector diagram');
    const g = d.g.si, m = d.m.si, fa = d.fa.si, ff = d.ff.si;
    const fg = m * g;
    const fn = fg;
    const fnet = fa - ff;
    const maxF = Math.max(fg, fn, Math.abs(fa), Math.abs(ff), 1e-9);
    const scale = 88 / maxF;
    const cx = 280, cy = 152, bw = 64, bh = 44;

    svg.appendChild(svgEl('line', { x1: 80, y1: cy + bh / 2, x2: 480, y2: cy + bh / 2, class: 'sci-diag-surface' }));
    svg.appendChild(svgEl('rect', { x: cx - bw / 2, y: cy - bh / 2, width: bw, height: bh, rx: 4, class: 'sci-diag-body' }));
    addSvgText(svg, cx, cy + 4, `${fmt(d.m.raw)} ${d.m.unit}`, { 'text-anchor': 'middle', class: 'sci-diag-body-lbl' });

    const vec = (x1, y1, x2, y2, cls, marker, lx, ly, anchor, lbl) => {
      if (Math.hypot(x2 - x1, y2 - y1) < 2) return;
      svg.appendChild(svgEl('line', { x1, y1, x2, y2, class: cls, 'marker-end': `url(#${marker})` }));
      addSvgText(svg, lx, ly, lbl, { 'text-anchor': anchor, class: 'sci-diag-label' });
    };

    const lenFn = Math.max(24, fn * scale);
    const lenFg = Math.max(24, fg * scale);
    vec(cx, cy - bh / 2, cx, cy - bh / 2 - lenFn, 'sci-diag-vec-teal', 'sci-arr-teal', cx + 10, cy - bh / 2 - lenFn + 8, 'start', `F_N = ${fmt(fn)} N`);
    vec(cx, cy + bh / 2, cx, cy + bh / 2 + lenFg, 'sci-diag-vec-navy', 'sci-arr-navy', cx + 10, cy + bh / 2 + lenFg - 4, 'start', `F_g = ${fmt(fg)} N`);

    if (fa !== 0) {
      const dir = fa >= 0 ? 1 : -1;
      const len = Math.max(24, Math.abs(fa) * scale);
      const sx = cx + dir * (bw / 2);
      const ex = sx + dir * len;
      vec(sx, cy, ex, cy, 'sci-diag-vec-teal', 'sci-arr-teal', ex + dir * 8, cy + 4, dir > 0 ? 'start' : 'end', `F_a = ${fmt(fa)} N`);
    }
    if (ff !== 0) {
      const dir = ff >= 0 ? -1 : 1;
      const len = Math.max(24, Math.abs(ff) * scale);
      const sx = cx + dir * (bw / 2);
      const ex = sx + dir * len;
      vec(sx, cy, ex, cy, 'sci-diag-vec-navy', 'sci-arr-navy', ex + dir * 8, cy + 4, dir > 0 ? 'start' : 'end', `F_f = ${fmt(ff)} N`);
    }

    return {
      svg,
      title: 'Free-Body Diagram',
      meta: `Model: horizontal surface, F_g = F_N = m·g = ${fmt(fg)} N, F_net,x = ${fmt(fnet)} N, a_x = ${fmt(fnet / m)} m/s².`
    };
  }

  function drawProjectile(d) {
    const W = 560, H = 300;
    const svg = createSvg(W, H, 'Projectile trajectory diagram');
    const v0 = d.v0.si, th = d.ang.si, g = d.g.si, y0 = d.y0 ? d.y0.si : 0;
    if (th <= 0 || th >= Math.PI / 2) return { error: 'Launch angle must be strictly between 0 and 90 deg' };
    const vx = v0 * Math.cos(th), vy = v0 * Math.sin(th);
    const tFlight = (vy + Math.sqrt(vy * vy + 2 * g * y0)) / g;
    const range = vx * tFlight;
    const tApex = vy / g;
    const xApex = vx * tApex;
    const yApex = y0 + (vy * vy) / (2 * g);

    const padL = 62, padR = 36, padT = 34, padB = 46;
    const pw = W - padL - padR, ph = H - padT - padB;
    const maxX = Math.max(range, 1e-6) * 1.08;
    const maxY = Math.max(yApex, y0, 1e-6) * 1.18;
    const sx = (x) => padL + (x / maxX) * pw;
    const sy = (y) => padT + ph - (y / maxY) * ph;

    svg.appendChild(svgEl('line', { x1: padL, y1: padT + ph, x2: W - padR, y2: padT + ph, class: 'sci-diag-axis' }));
    svg.appendChild(svgEl('line', { x1: padL, y1: padT, x2: padL, y2: padT + ph, class: 'sci-diag-axis' }));

    const pts = [];
    const N = 60;
    for (let i = 0; i <= N; i++) {
      const t = (tFlight * i) / N;
      const x = vx * t;
      const y = Math.max(0, y0 + vy * t - 0.5 * g * t * t);
      pts.push(`${sx(x).toFixed(1)},${sy(y).toFixed(1)}`);
    }
    svg.appendChild(svgEl('polyline', { points: pts.join(' '), class: 'sci-diag-curve-teal' }));

    svg.appendChild(svgEl('circle', { cx: sx(xApex), cy: sy(yApex), r: 4, class: 'sci-diag-dot-navy' }));
    svg.appendChild(svgEl('line', { x1: sx(xApex), y1: sy(yApex), x2: sx(xApex), y2: sy(0), class: 'sci-diag-guide' }));
    addSvgText(svg, sx(xApex), sy(yApex) - 10, `Apex (${fmt(xApex)} m, ${fmt(yApex)} m)`, { 'text-anchor': 'middle' });

    svg.appendChild(svgEl('circle', { cx: sx(range), cy: sy(0), r: 4, class: 'sci-diag-dot-teal' }));
    addSvgText(svg, sx(range), sy(0) + 18, `R = ${fmt(range)} m`, { 'text-anchor': 'middle' });
    addSvgText(svg, padL - 8, sy(y0) + 4, fmt(y0), { 'text-anchor': 'end', class: 'sci-diag-tick' });
    addSvgText(svg, padL - 8, padT + 6, 'y (m)', { 'text-anchor': 'end', class: 'sci-diag-tick' });
    addSvgText(svg, W - padR, padT + ph + 32, 'x (m)', { 'text-anchor': 'end', class: 'sci-diag-tick' });

    return {
      svg,
      title: 'Projectile Trajectory',
      meta: `Model: vacuum, uniform g = ${fmt(g)} m/s². Flight time = ${fmt(tFlight)} s, Range = ${fmt(range)} m, Max height = ${fmt(yApex)} m.`
    };
  }

  function drawCircuit(d) {
    const W = 560, H = 280;
    const svg = createSvg(W, H, 'Series resistor circuit diagram');
    const V = d.v.si;
    const rs = [d.r1, d.r2];
    if (d.r3) rs.push(d.r3);
    const req = rs.reduce((s, r) => s + r.si, 0);
    const I = V / req;

    const xL = 90, xR = 470, yT = 76, yB = 212;
    svg.appendChild(svgEl('line', { x1: xL, y1: yT, x2: xL, y2: 126, class: 'sci-diag-wire' }));
    svg.appendChild(svgEl('line', { x1: xL, y1: 162, x2: xL, y2: yB, class: 'sci-diag-wire' }));
    svg.appendChild(svgEl('line', { x1: xL, y1: yB, x2: xR, y2: yB, class: 'sci-diag-wire' }));
    svg.appendChild(svgEl('line', { x1: xR, y1: yT, x2: xR, y2: yB, class: 'sci-diag-wire' }));

    svg.appendChild(svgEl('line', { x1: xL - 18, y1: 126, x2: xL + 18, y2: 126, class: 'sci-diag-vec-navy' }));
    svg.appendChild(svgEl('line', { x1: xL - 10, y1: 140, x2: xL + 10, y2: 140, class: 'sci-diag-wire' }));
    svg.appendChild(svgEl('line', { x1: xL - 18, y1: 150, x2: xL + 18, y2: 150, class: 'sci-diag-vec-navy' }));
    svg.appendChild(svgEl('line', { x1: xL - 10, y1: 162, x2: xL + 10, y2: 162, class: 'sci-diag-wire' }));
    addSvgText(svg, xL - 26, 148, `${fmt(V)} V`, { 'text-anchor': 'end' });

    const seg = (xR - xL) / rs.length;
    let curX = xL;
    rs.forEach((r, idx) => {
      const mid = xL + seg * (idx + 0.5);
      const rw = 56;
      svg.appendChild(svgEl('line', { x1: curX, y1: yT, x2: mid - rw / 2, y2: yT, class: 'sci-diag-wire' }));
      let path = `M ${mid - rw / 2} ${yT}`;
      const z = 6;
      for (let j = 0; j < z; j++) {
        const px = mid - rw / 2 + ((j + 0.5) * rw) / z;
        const py = yT + (j % 2 === 0 ? -10 : 10);
        path += ` L ${px.toFixed(1)} ${py}`;
      }
      path += ` L ${mid + rw / 2} ${yT}`;
      svg.appendChild(svgEl('path', { d: path, class: 'sci-diag-curve-teal' }));
      addSvgText(svg, mid, yT - 20, `${r.name} = ${fmt(r.raw)} ${r.unit}`, { 'text-anchor': 'middle' });
      addSvgText(svg, mid, yT + 28, `ΔV = ${fmt(I * r.si)} V`, { 'text-anchor': 'middle', class: 'sci-diag-tick' });
      curX = mid + rw / 2;
    });
    svg.appendChild(svgEl('line', { x1: curX, y1: yT, x2: xR, y2: yT, class: 'sci-diag-wire' }));

    svg.appendChild(svgEl('line', { x1: 230, y1: yB + 16, x2: 330, y2: yB + 16, class: 'sci-diag-vec-teal', 'marker-end': 'url(#sci-arr-teal)' }));
    addSvgText(svg, 280, yB + 36, `I = ${fmt(I)} A`, { 'text-anchor': 'middle' });

    return {
      svg,
      title: 'Series Resistor Circuit',
      meta: `Model: ideal DC source & ohmic resistors in series. R_eq = ${fmt(req)} Ω, I = ${fmt(I)} A, P = ${fmt(V * I)} W.`
    };
  }

  function drawPvCurve(d) {
    const W = 560, H = 300;
    const svg = createSvg(W, H, 'Thermodynamic PV diagram');
    const p1 = d.p1.si, v1 = d.v1.si, v2 = d.v2.si;
    const gamma = d.gamma ? d.gamma.si : 1.4;
    if (gamma <= 1) return { error: 'Adiabatic index gamma must be > 1' };
    if (Math.abs(v2 - v1) < 1e-12) return { error: 'v1 and v2 must be distinct' };

    const p2Iso = p1 * (v1 / v2);
    const p2Ad = p1 * Math.pow(v1 / v2, gamma);
    const wIso = p1 * v1 * Math.log(v2 / v1);
    const wAd = (p1 * v1 - p2Ad * v2) / (gamma - 1);

    const padL = 70, padR = 36, padT = 34, padB = 46;
    const pw = W - padL - padR, ph = H - padT - padB;
    const vMin = Math.min(v1, v2) * 0.8, vMax = Math.max(v1, v2) * 1.15;
    const pMax = Math.max(p1, p2Iso, p2Ad) * 1.15;
    const sx = (v) => padL + ((v - vMin) / (vMax - vMin)) * pw;
    const sy = (p) => padT + ph - (p / pMax) * ph;

    svg.appendChild(svgEl('line', { x1: padL, y1: padT + ph, x2: W - padR, y2: padT + ph, class: 'sci-diag-axis' }));
    svg.appendChild(svgEl('line', { x1: padL, y1: padT, x2: padL, y2: padT + ph, class: 'sci-diag-axis' }));

    const N = 50;
    const isoPts = [], adPts = [];
    for (let i = 0; i <= N; i++) {
      const v = v1 + ((v2 - v1) * i) / N;
      isoPts.push(`${sx(v).toFixed(1)},${sy(p1 * v1 / v).toFixed(1)}`);
      adPts.push(`${sx(v).toFixed(1)},${sy(p1 * Math.pow(v1 / v, gamma)).toFixed(1)}`);
    }
    const areaPts = `${sx(v1).toFixed(1)},${sy(0).toFixed(1)} ${isoPts.join(' ')} ${sx(v2).toFixed(1)},${sy(0).toFixed(1)}`;
    svg.appendChild(svgEl('polygon', { points: areaPts, class: 'sci-diag-fill-teal' }));
    svg.appendChild(svgEl('polyline', { points: isoPts.join(' '), class: 'sci-diag-curve-teal' }));
    svg.appendChild(svgEl('polyline', { points: adPts.join(' '), class: 'sci-diag-curve-navy-dash' }));

    svg.appendChild(svgEl('circle', { cx: sx(v1), cy: sy(p1), r: 4, class: 'sci-diag-dot-navy' }));
    svg.appendChild(svgEl('circle', { cx: sx(v2), cy: sy(p2Iso), r: 4, class: 'sci-diag-dot-teal' }));
    addSvgText(svg, sx(v1) + 8, sy(p1) - 8, '1 (P₁, V₁)', { 'text-anchor': 'start' });
    addSvgText(svg, sx(v2) - 8, sy(p2Iso) - 10, '2 iso', { 'text-anchor': 'end' });
    addSvgText(svg, sx(v2) - 8, sy(p2Ad) + 16, '2 adiab', { 'text-anchor': 'end', class: 'sci-diag-tick' });
    addSvgText(svg, padL - 8, padT + 6, 'P (Pa)', { 'text-anchor': 'end', class: 'sci-diag-tick' });
    addSvgText(svg, W - padR, padT + ph + 32, 'V (m³)', { 'text-anchor': 'end', class: 'sci-diag-tick' });

    return {
      svg,
      title: 'Thermodynamic P–V Diagram',
      meta: `Model: ideal gas (γ = ${fmt(gamma)}). Isothermal W = ${fmt(wIso)} J; Adiabatic W = ${fmt(wAd)} J.`
    };
  }

  function drawThinLens(d) {
    const W = 560, H = 300;
    const svg = createSvg(W, H, 'Thin lens ray optics diagram');
    const f = d.f.si, doDist = d.do.si, ho = d.ho.si;
    if (Math.abs(doDist - f) < 1e-9) return { error: 'Object at focal point produces image at infinity' };
    const di = 1 / (1 / f - 1 / doDist);
    const mag = -di / doDist;
    const hi = mag * ho;

    const cx = 280, cy = 155;
    const maxX = Math.max(Math.abs(doDist), Math.abs(di), Math.abs(f) * 1.4, 1e-6);
    const scaleX = 210 / maxX;
    const maxY = Math.max(Math.abs(ho), Math.abs(hi), 1e-6);
    const scaleY = 82 / maxY;

    const ox = cx - doDist * scaleX, oy = cy - ho * scaleY;
    const ix = cx + di * scaleX, iy = cy - hi * scaleY;

    svg.appendChild(svgEl('line', { x1: 24, y1: cy, x2: W - 24, y2: cy, class: 'sci-diag-axis' }));
    svg.appendChild(svgEl('line', { x1: cx, y1: 36, x2: cx, y2: 274, class: 'sci-diag-vec-navy', 'marker-start': 'url(#sci-arr-navy)', 'marker-end': 'url(#sci-arr-navy)' }));

    const fxL = cx - Math.abs(f) * scaleX, fxR = cx + Math.abs(f) * scaleX;
    svg.appendChild(svgEl('circle', { cx: fxL, cy, r: 3.5, class: 'sci-diag-dot-navy' }));
    svg.appendChild(svgEl('circle', { cx: fxR, cy, r: 3.5, class: 'sci-diag-dot-navy' }));
    addSvgText(svg, fxL, cy + 18, 'F', { 'text-anchor': 'middle', class: 'sci-diag-tick' });
    addSvgText(svg, fxR, cy + 18, "F'", { 'text-anchor': 'middle', class: 'sci-diag-tick' });

    svg.appendChild(svgEl('line', { x1: ox, y1: oy, x2: cx, y2: oy, class: 'sci-diag-ray' }));
    svg.appendChild(svgEl('line', { x1: cx, y1: oy, x2: ix, y2: iy, class: di > 0 ? 'sci-diag-ray' : 'sci-diag-ray-dash' }));
    svg.appendChild(svgEl('line', { x1: ox, y1: oy, x2: ix, y2: iy, class: 'sci-diag-ray' }));

    svg.appendChild(svgEl('line', { x1: ox, y1: cy, x2: ox, y2: oy, class: 'sci-diag-vec-teal', 'marker-end': 'url(#sci-arr-teal)' }));
    addSvgText(svg, ox, oy - 10, 'Object', { 'text-anchor': 'middle' });

    svg.appendChild(svgEl('line', {
      x1: ix, y1: cy, x2: ix, y2: iy,
      class: di > 0 ? 'sci-diag-vec-navy' : 'sci-diag-curve-navy-dash',
      'marker-end': 'url(#sci-arr-navy)'
    }));
    addSvgText(svg, ix, iy + (hi >= 0 ? -10 : 18), di > 0 ? 'Real image' : 'Virtual image', { 'text-anchor': 'middle' });

    return {
      svg,
      title: 'Thin Lens Ray Optics',
      meta: `Model: paraxial thin lens (1/f = 1/d_o + 1/d_i). d_i = ${fmt(di)} m, m = ${fmt(mag)}×, h_i = ${fmt(hi)} m.`
    };
  }

  function drawFluidFlow(d) {
    const W = 560, H = 280;
    const svg = createSvg(W, H, 'Venturi fluid flow diagram');
    const d1 = d.d1.si, d2 = d.d2.si, v1 = d.v1.si, rho = d.rho.si;
    const v2 = v1 * Math.pow(d1 / d2, 2);
    const dP = 0.5 * rho * (v2 * v2 - v1 * v1);

    const cy = 140;
    const maxD = Math.max(d1, d2);
    const r1 = Math.max(24, (d1 / maxD) * 66);
    const r2 = Math.max(16, (d2 / maxD) * 66);

    const topPath = `M 50 ${cy - r1} L 190 ${cy - r1} C 245 ${cy - r1}, 265 ${cy - r2}, 320 ${cy - r2} L 510 ${cy - r2}`;
    const botPath = `M 50 ${cy + r1} L 190 ${cy + r1} C 245 ${cy + r1}, 265 ${cy + r2}, 320 ${cy + r2} L 510 ${cy + r2}`;
    const fillPath = `${topPath} L 510 ${cy + r2} L 320 ${cy + r2} C 265 ${cy + r2}, 245 ${cy + r1}, 190 ${cy + r1} L 50 ${cy + r1} Z`;

    svg.appendChild(svgEl('path', { d: fillPath, class: 'sci-diag-fill-teal' }));
    svg.appendChild(svgEl('path', { d: topPath, class: 'sci-diag-pipe' }));
    svg.appendChild(svgEl('path', { d: botPath, class: 'sci-diag-pipe' }));

    [-0.5, 0, 0.5].forEach((f) => {
      const y1 = cy + f * r1, y2 = cy + f * r2;
      const p = `M 70 ${y1} L 190 ${y1} C 245 ${y1}, 265 ${y2}, 320 ${y2} L 490 ${y2}`;
      svg.appendChild(svgEl('path', { d: p, class: 'sci-diag-guide' }));
    });

    svg.appendChild(svgEl('line', { x1: 95, y1: cy, x2: 155, y2: cy, class: 'sci-diag-vec-navy', 'marker-end': 'url(#sci-arr-navy)' }));
    addSvgText(svg, 125, cy - r1 - 12, `d₁=${fmt(d.d1.raw)} ${d.d1.unit}, v₁=${fmt(v1)} m/s`, { 'text-anchor': 'middle' });

    svg.appendChild(svgEl('line', { x1: 375, y1: cy, x2: 455, y2: cy, class: 'sci-diag-vec-teal', 'marker-end': 'url(#sci-arr-teal)' }));
    addSvgText(svg, 415, cy - r2 - 12, `d₂=${fmt(d.d2.raw)} ${d.d2.unit}, v₂=${fmt(v2)} m/s`, { 'text-anchor': 'middle' });

    return {
      svg,
      title: 'Steady Incompressible Fluid Flow',
      meta: `Model: continuity + Bernoulli (ρ = ${fmt(rho)} kg/m³). v₂ = ${fmt(v2)} m/s, ΔP = P₁ − P₂ = ${fmt(dP)} Pa.`
    };
  }

  function drawPhasePortrait(d) {
    const W = 560, H = 300;
    const svg = createSvg(W, H, 'Damped harmonic oscillator phase portrait');
    const m = d.m.si, k = d.k.si, c = d.c.si, x0 = d.x0.si, v0 = d.v0 ? d.v0.si : 0;
    const wn = Math.sqrt(k / m);
    const zeta = c / (2 * Math.sqrt(k * m));
    const T = (2 * Math.PI) / wn;
    const dt = T / 60;
    const steps = 260;

    let x = x0, v = v0;
    const traj = [[x, v]];
    let maxX = Math.abs(x) || 1e-6, maxV = Math.abs(v) || wn * maxX;
    for (let i = 0; i < steps; i++) {
      const f = (xx, vv) => (-c * vv - k * xx) / m;
      const k1x = v, k1v = f(x, v);
      const k2x = v + 0.5 * dt * k1v, k2v = f(x + 0.5 * dt * k1x, v + 0.5 * dt * k1v);
      const k3x = v + 0.5 * dt * k2v, k3v = f(x + 0.5 * dt * k2x, v + 0.5 * dt * k2v);
      const k4x = v + dt * k3v, k4v = f(x + dt * k3x, v + dt * k3v);
      x += (dt / 6) * (k1x + 2 * k2x + 2 * k3x + k4x);
      v += (dt / 6) * (k1v + 2 * k2v + 2 * k3v + k4v);
      traj.push([x, v]);
      if (Math.abs(x) > maxX) maxX = Math.abs(x);
      if (Math.abs(v) > maxV) maxV = Math.abs(v);
    }

    const cx = 280, cy = 150, rx = 200, ry = 105;
    const sx = (xx) => cx + (xx / (maxX * 1.15)) * rx;
    const sy = (vv) => cy - (vv / (maxV * 1.15)) * ry;

    svg.appendChild(svgEl('line', { x1: cx - rx - 16, y1: cy, x2: cx + rx + 16, y2: cy, class: 'sci-diag-axis' }));
    svg.appendChild(svgEl('line', { x1: cx, y1: cy - ry - 14, x2: cx, y2: cy + ry + 14, class: 'sci-diag-axis' }));

    const pts = traj.map(([xx, vv]) => `${sx(xx).toFixed(1)},${sy(vv).toFixed(1)}`).join(' ');
    svg.appendChild(svgEl('polyline', { points: pts, class: 'sci-diag-curve-teal' }));
    svg.appendChild(svgEl('circle', { cx: sx(x0), cy: sy(v0), r: 4.5, class: 'sci-diag-dot-navy' }));
    addSvgText(svg, sx(x0) + 8, sy(v0) - 8, `(x₀, v₀)`, { 'text-anchor': 'start' });
    addSvgText(svg, cx + rx + 12, cy - 8, 'x (m)', { 'text-anchor': 'end', class: 'sci-diag-tick' });
    addSvgText(svg, cx + 8, cy - ry - 4, 'v (m/s)', { 'text-anchor': 'start', class: 'sci-diag-tick' });

    return {
      svg,
      title: 'Oscillator Phase Portrait',
      meta: `Model: m·x'' + c·x' + k·x = 0 (RK4). ω_n = ${fmt(wn)} rad/s, ζ = ${fmt(zeta)} (${zeta < 1 ? 'underdamped' : zeta > 1 ? 'overdamped' : 'critically damped'}).`
    };
  }

  function drawMagneticWire(d) {
    const W = 560, H = 280;
    const svg = createSvg(W, H, 'Magnetic field around a straight current-carrying wire');
    const I = d.i.si, r = d.r.si;
    if (I === 0) return { error: 'Current must be non-zero' };
    const B = (MU0 * Math.abs(I)) / (2 * Math.PI * r);
    const cx = 240, cy = 140;
    const outOfPage = I > 0;

    [38, 72, 106].forEach((rad, idx) => {
      svg.appendChild(svgEl('circle', { cx, cy, r: rad, class: idx === 1 ? 'sci-diag-curve-teal' : 'sci-diag-guide' }));
      const ax = cx + rad, ay = cy;
      const dy = outOfPage ? -10 : 10;
      svg.appendChild(svgEl('line', { x1: ax, y1: ay - dy, x2: ax, y2: ay + dy, class: 'sci-diag-vec-teal', 'marker-end': 'url(#sci-arr-teal)' }));
    });

    svg.appendChild(svgEl('circle', { cx, cy, r: 14, class: 'sci-diag-body' }));
    if (outOfPage) {
      svg.appendChild(svgEl('circle', { cx, cy, r: 4, class: 'sci-diag-dot-navy' }));
    } else {
      svg.appendChild(svgEl('line', { x1: cx - 6, y1: cy - 6, x2: cx + 6, y2: cy + 6, class: 'sci-diag-vec-navy' }));
      svg.appendChild(svgEl('line', { x1: cx - 6, y1: cy + 6, x2: cx + 6, y2: cy - 6, class: 'sci-diag-vec-navy' }));
    }

    svg.appendChild(svgEl('line', { x1: cx, y1: cy, x2: cx + 72, y2: cy, class: 'sci-diag-vec-navy', 'marker-end': 'url(#sci-arr-navy)' }));
    addSvgText(svg, cx + 36, cy - 8, `r = ${fmt(d.r.raw)} ${d.r.unit}`, { 'text-anchor': 'middle' });
    addSvgText(svg, 385, 118, `I = ${fmt(I)} A (${outOfPage ? 'out of page' : 'into page'})`, { 'text-anchor': 'start' });
    addSvgText(svg, 385, 144, `B(r) = ${fmt(B)} T`, { 'text-anchor': 'start' });
    addSvgText(svg, 385, 168, `Field: ${outOfPage ? 'CCW' : 'CW'} (right-hand rule)`, { 'text-anchor': 'start', class: 'sci-diag-tick' });

    return {
      svg,
      title: 'Magnetic Field Around Wire',
      meta: `Model: infinite straight wire in vacuum, B = μ₀|I| / (2πr) = ${fmt(B)} T.`
    };
  }

  function drawOrbit(d) {
    const W = 560, H = 290;
    const svg = createSvg(W, H, 'Keplerian elliptical orbit diagram');
    const a = d.a.si, e = d.e.si;
    if (!(a > 0)) return { error: 'Semimajor axis a must be positive' };
    if (e < 0 || e >= 1) return { error: 'Eccentricity e must satisfy 0 <= e < 1' };
    const b = a * Math.sqrt(1 - e * e);
    const c = a * e;
    const rp = a * (1 - e), ra = a * (1 + e);

    const cx = 280, cy = 148;
    const rx = Math.min(185, 106 * a / b), ry = rx * (b / a);
    const fc = rx * e;

    svg.appendChild(svgEl('ellipse', { cx, cy, rx, ry, class: 'sci-diag-curve-teal' }));
    svg.appendChild(svgEl('line', { x1: cx - rx - 14, y1: cy, x2: cx + rx + 14, y2: cy, class: 'sci-diag-guide' }));
    svg.appendChild(svgEl('line', { x1: cx, y1: cy - ry - 12, x2: cx, y2: cy + ry + 12, class: 'sci-diag-guide' }));

    svg.appendChild(svgEl('circle', { cx: cx + fc, cy, r: 8, class: 'sci-diag-dot-navy' }));
    addSvgText(svg, cx + fc, cy + 24, 'Focus', { 'text-anchor': 'middle', class: 'sci-diag-tick' });

    svg.appendChild(svgEl('circle', { cx: cx + rx, cy, r: 4, class: 'sci-diag-dot-teal' }));
    addSvgText(svg, cx + rx + 8, cy - 8, 'Periapsis', { 'text-anchor': 'start' });

    svg.appendChild(svgEl('circle', { cx: cx - rx, cy, r: 4, class: 'sci-diag-dot-teal' }));
    addSvgText(svg, cx - rx - 8, cy - 8, 'Apoapsis', { 'text-anchor': 'end' });

    addSvgText(svg, cx, cy - ry - 16, `a = ${fmt(d.a.raw)} ${d.a.unit}, e = ${fmt(e)}`, { 'text-anchor': 'middle' });

    return {
      svg,
      title: 'Elliptical Orbit',
      meta: `Model: two-body Keplerian ellipse. r_p = ${fmt(rp / d.a.scale)} ${d.a.unit}, r_a = ${fmt(ra / d.a.scale)} ${d.a.unit}, c = ${fmt(c / d.a.scale)} ${d.a.unit}.`
    };
  }

  const REGISTRY = {
    'free-body': {
      spec: [
        { key: 'm', label: 'mass', dim: 'mass', pos: true },
        { key: 'g', label: 'gravity', dim: 'accel', pos: true },
        { key: 'fa', label: 'applied', dim: 'force' },
        { key: 'ff', label: 'friction', dim: 'force' }
      ],
      render: drawFreeBody
    },
    'projectile': {
      spec: [
        { key: 'v0', label: 'v0', dim: 'speed', pos: true },
        { key: 'ang', label: 'angle', dim: 'angle', pos: true },
        { key: 'g', label: 'gravity', dim: 'accel', pos: true },
        { key: 'y0', label: 'y0', dim: 'length', nonneg: true, opt: true }
      ],
      render: drawProjectile
    },
    'circuit': {
      spec: [
        { key: 'v', label: 'voltage', dim: 'voltage', pos: true },
        { key: 'r1', label: 'r1', dim: 'resistance', pos: true },
        { key: 'r2', label: 'r2', dim: 'resistance', pos: true },
        { key: 'r3', label: 'r3', dim: 'resistance', pos: true, opt: true }
      ],
      render: drawCircuit
    },
    'pv-curve': {
      spec: [
        { key: 'p1', label: 'p1', dim: 'pressure', pos: true },
        { key: 'v1', label: 'v1', dim: 'volume', pos: true },
        { key: 'v2', label: 'v2', dim: 'volume', pos: true },
        { key: 'gamma', label: 'gamma', dim: 'dimless', pos: true, opt: true }
      ],
      render: drawPvCurve
    },
    'thin-lens': {
      spec: [
        { key: 'f', label: 'focal', dim: 'length' },
        { key: 'do', label: 'object_dist', dim: 'length', pos: true },
        { key: 'ho', label: 'object_height', dim: 'length', pos: true }
      ],
      render: drawThinLens
    },
    'fluid-flow': {
      spec: [
        { key: 'd1', label: 'd1', dim: 'length', pos: true },
        { key: 'd2', label: 'd2', dim: 'length', pos: true },
        { key: 'v1', label: 'v1', dim: 'speed', pos: true },
        { key: 'rho', label: 'rho', dim: 'density', pos: true }
      ],
      render: drawFluidFlow
    },
    'phase-portrait': {
      spec: [
        { key: 'm', label: 'mass', dim: 'mass', pos: true },
        { key: 'k', label: 'stiffness', dim: 'stiffness', pos: true },
        { key: 'c', label: 'damping', dim: 'damping', nonneg: true },
        { key: 'x0', label: 'x0', dim: 'length' },
        { key: 'v0', label: 'v0', dim: 'speed', opt: true }
      ],
      render: drawPhasePortrait
    },
    'magnetic-wire': {
      spec: [
        { key: 'i', label: 'current', dim: 'current' },
        { key: 'r', label: 'radius', dim: 'length', pos: true }
      ],
      render: drawMagneticWire
    },
    'orbit': {
      spec: [
        { key: 'a', label: 'semi_major', dim: 'length', pos: true },
        { key: 'e', label: 'eccentricity', dim: 'dimless', nonneg: true }
      ],
      render: drawOrbit
    }
  };

  function renderErrorCard(dir, msg) {
    const card = el('div', null, 'sci-diag-card sci-diag-error');
    const hdr = el('div', `Diagram error (line ${dir.line}): ${dir.kind}`, 'sci-diag-header');
    const body = el('p', msg, 'sci-diag-err-msg');
    card.appendChild(hdr);
    card.appendChild(body);
    return card;
  }

  function renderDiagramCard(dir, res) {
    const card = el('div', null, 'sci-diag-card');
    const top = el('div', null, 'sci-diag-top');
    top.appendChild(el('span', `${res.title} (line ${dir.line})`, 'sci-diag-header'));

    if (hasFn(typeof save !== 'undefined' ? save : null) && hasFn(typeof action !== 'undefined' ? action : null)) {
      const bar = el('div', null, 'sci-diag-actions');
      bar.appendChild(action('Export SVG', () => {
        const ser = new XMLSerializer().serializeToString(res.svg);
        save(`diagram-${dir.kind}-L${dir.line}.svg`, 'image/svg+xml;charset=utf-8', ser);
      }));
      top.appendChild(bar);
    }

    card.appendChild(top);
    card.appendChild(res.svg);
    card.appendChild(el('p', res.meta, 'sci-diag-meta'));
    return card;
  }

  function init() {
    const calc = document.getElementById('calculations');
    if (!calc) return;
    const src = getSourceText();
    if (!src) return;
    const directives = parseDirectives(src);
    if (!directives.length) return;

    const index = buildVarIndex();
    const wrap = el('section', null, 'sci-diag-section');
    wrap.setAttribute('aria-label', 'Scientific illustrations');

    for (const dir of directives) {
      const entry = REGISTRY[dir.kind];
      if (!entry) {
        wrap.appendChild(renderErrorCard(dir, `Unknown diagram kind "${dir.kind}". Supported: ${Object.keys(REGISTRY).join(', ')}.`));
        continue;
      }
      const resVars = resolveVars(dir.vars, entry.spec, index);
      if (resVars.error) {
        wrap.appendChild(renderErrorCard(dir, resVars.error));
        continue;
      }
      const out = entry.render(resVars.data);
      if (out.error) {
        wrap.appendChild(renderErrorCard(dir, out.error));
        continue;
      }
      wrap.appendChild(renderDiagramCard(dir, out));
    }

    const heading = calc.querySelector('h1, h2, h3, h4');
    if (heading && heading.parentNode === calc) {
      heading.insertAdjacentElement('afterend', wrap);
    } else {
      calc.insertBefore(wrap, calc.firstChild);
    }
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init, { once: true });
  } else {
    init();
  }
})();
