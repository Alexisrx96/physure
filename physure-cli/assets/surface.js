function renderSurfaceTools(figure, grid) {
  const NS = "http://www.w3.org/2000/svg";
  const { x, y, z, labels } = grid;
  const nx = x.length, ny = y.length;
  const regular = axis => {
    const step = axis[1] - axis[0];
    return axis.length > 1 && step > 0 && axis.every((v,i) => Number.isFinite(v) &&
      (!i || (v > axis[i-1] && Math.abs(v-axis[i-1]-step) <= step * 1e-7)));
  };
  if (!regular(x) || !regular(y) || z.length !== nx * ny || !z.every(Number.isFinite)) return;

  const el = (tag, attrs, text, parent) => {
    const n = document.createElementNS(NS, tag);
    for (const k in attrs || {}) n.setAttribute(k, attrs[k]);
    if (text != null) n.textContent = String(text);
    if (parent) parent.appendChild(n);
    return n;
  };
  const h = (tag, props, text) => {
    const n = document.createElement(tag);
    Object.assign(n, props || {});
    if (text != null) n.textContent = String(text);
    return n;
  };
  const fmt = v => String(Number(Number(v).toPrecision(4)));
  let zmin = Infinity, zmax = -Infinity;
  for (const v of z) { if (v < zmin) zmin = v; if (v > zmax) zmax = v; }
  const span = zmax - zmin;
  const lerp = (a, b, t) => Math.round(a + (b - a) * t);
  const color = v => {
    const t = span ? Math.max(0, Math.min(1, (v - zmin) / span)) : 0.5;
    const lo = [255, 255, 255], mid = [20, 160, 160], hi = [10, 30, 80];
    const c = t < 0.5 ? [0, 1, 2].map(i => lerp(lo[i], mid[i], t * 2)) : [0, 1, 2].map(i => lerp(mid[i], hi[i], (t - 0.5) * 2));
    return "rgb(" + c.join(",") + ")";
  };
  const details = h("details");
  details.style.cssText = "background:#fff;color:#0a1e50;border:1px solid #0e7c86;border-radius:6px;padding:.5em;margin-top:.5em;font:14px sans-serif";
  details.appendChild(h("summary", { tabIndex: 0 }, "Heatmap, contours and cross-section"));
  const controls = h("div");
  controls.style.cssText = "display:flex;flex-wrap:wrap;gap:1em;align-items:center;margin:.5em 0";
  const cLab = h("label"); const cChk = h("input", { type: "checkbox" });
  cLab.append(cChk, " Contours ");
  const cNum = h("input", { type: "number", min: 1, max: 20, value: 5 });
  cNum.style.width = "4em"; cNum.setAttribute("aria-label", "Number of contour levels");

  const rLab = h("label"); const rng = h("input", { type: "range", min: 0, max: ny - 1, step: 1, value: Math.floor(ny / 2) });
  const rOut = h("output");
  rLab.append(labels[1] + " = ", rng, " ", rOut);
  controls.append(cLab, cNum, rLab);
  const live = h("div", { role: "status" }); live.setAttribute("aria-live", "polite");
  details.append(controls);
  const heat = el("svg", { viewBox: "0 0 560 380", role: "img", width: "100%", "aria-label": "Heatmap of " + labels[2] + " over " + labels[0] + " and " + labels[1] });
  heat.style.cssText = "max-width:640px;height:auto;background:#fff;display:block";
  const line = el("svg", { viewBox: "0 0 560 260", role: "img", width: "100%", "aria-label": labels[2] + " versus " + labels[0] + " at selected row" });
  line.style.cssText = "max-width:640px;height:auto;background:#fff;display:block;margin-top:.5em";
  details.append(heat, line, live);
  figure.appendChild(details);
  const P = { l: 60, t: 15, w: 400, h: 300 };
  const xmin = x[0], xmax = x[nx - 1], ymin = y[0], ymax = y[ny - 1];
  const sx = v => P.l + (nx > 1 ? (v - xmin) / (xmax - xmin) : 0.5) * P.w;
  const sy = v => P.t + P.h - (ny > 1 ? (v - ymin) / (ymax - ymin) : 0.5) * P.h;
  const cw = P.w / Math.max(nx - 1, 1), ch = P.h / Math.max(ny - 1, 1);
  const txt = (svg, X, Y, s, anchor, extra) => el("text", Object.assign({ x: X, y: Y, "text-anchor": anchor || "middle", fill: "#0a1e50", "font-size": 12 }, extra), s, svg);
  function axes(svg, x0, y0, w, hh, xa, ya, xl, yl) {
    el("rect", { x: x0, y: y0, width: w, height: hh, fill: "none", stroke: "#0a1e50" }, null, svg);
    for (let i = 0; i <= 4; i++) {
      const f = i / 4;
      txt(svg, x0 + f * w, y0 + hh + 16, fmt(xa[0] + f * (xa[1] - xa[0])));
      txt(svg, x0 - 6, y0 + hh - f * hh + 4, fmt(ya[0] + f * (ya[1] - ya[0])), "end");
    }
    txt(svg, x0 + w / 2, y0 + hh + 34, xl);
    txt(svg, x0 - 46, y0 + hh / 2, yl, "middle", { transform: "rotate(-90 " + (x0 - 46) + " " + (y0 + hh / 2) + ")" });
  }
  for (let j = 0; j < ny; j++) for (let i = 0; i < nx; i++) {
    const r = el("rect", { x: sx(x[i]) - cw / 2, y: sy(y[j]) - ch / 2, width: cw + 0.5, height: ch + 0.5, fill: color(z[j * nx + i]) }, null, heat);
    el("title", {}, labels[0] + "=" + fmt(x[i]) + ", " + labels[1] + "=" + fmt(y[j]) + ", " + labels[2] + "=" + fmt(z[j * nx + i]), r);
  }
  const clip = el("clipPath", { id: "sc" + Math.random().toString(36).slice(2) }, null, heat);
  el("rect", { x: P.l, y: P.t, width: P.w, height: P.h }, null, clip);
  heat.querySelectorAll("rect").forEach(r => { if (r.parentNode === heat) r.setAttribute("clip-path", "url(#" + clip.id + ")"); });
  axes(heat, P.l, P.t, P.w, P.h, [xmin, xmax], [ymin, ymax], labels[0], labels[1]);
  const defs = el("defs", {}, null, heat);
  const gid = "lg" + Math.random().toString(36).slice(2);
  const grad = el("linearGradient", { id: gid, x1: 0, y1: 1, x2: 0, y2: 0 }, null, defs);
  for (let k = 0; k <= 10; k++) el("stop", { offset: k / 10, "stop-color": color(zmin + span * k / 10) }, null, grad);
  el("rect", { x: 490, y: P.t, width: 18, height: P.h, fill: "url(#" + gid + ")", stroke: "#0a1e50" }, null, heat);
  for (let i = 0; i <= 4; i++) txt(heat, 513, P.t + P.h - i / 4 * P.h + 4, fmt(zmin + span * i / 4), "start");
  txt(heat, 500, P.t + P.h + 34, labels[2]);
  const cg = el("g", { fill: "none", stroke: "#f2a900", "stroke-width": 1.2, "clip-path": "url(#" + clip.id + ")" }, null, heat);
  const rowMark = el("line", { stroke: "#c2185b", "stroke-width": 2, "stroke-dasharray": "5 3" }, null, heat);
  function drawContours() {
    cg.textContent = "";
    if (!cChk.checked || zmax === zmin || nx < 2 || ny < 2) return;
    const n = Math.max(1, Math.min(20, +cNum.value || 5));
    for (let k = 1; k <= n; k++) {
      const lv = zmin + span * k / (n + 1);
      let d = "";
      for (let j = 0; j < ny - 1; j++) for (let i = 0; i < nx - 1; i++) {
        const c = [[i, j], [i + 1, j], [i + 1, j + 1], [i, j + 1]].map(p => ({ X: x[p[0]], Y: y[p[1]], v: z[p[1] * nx + p[0]] }));
        const pts = [];
        for (let e = 0; e < 4; e++) {
          const a = c[e], b = c[(e + 1) % 4];
          if ((a.v < lv) !== (b.v < lv)) { const t = (lv - a.v) / (b.v - a.v); pts.push([sx(a.X + (b.X - a.X) * t), sy(a.Y + (b.Y - a.Y) * t)]); }
        }
        if (pts.length === 2) d += "M" + pts[0] + "L" + pts[1];
        else if (pts.length === 4) {
          // Resolve the ambiguous saddle using the bilinear interpolant.
          if ((c[0].v-lv)*(c[2].v-lv) < (c[1].v-lv)*(c[3].v-lv)) pts.push(pts.shift());
          d += "M" + pts[0] + "L" + pts[1] + "M" + pts[2] + "L" + pts[3];
        }
      }
      if (d) { const p = el("path", { d }, null, cg); el("title", {}, "Contour level " + fmt(lv), p); }
    }
  }
  function drawLine() {
    const j = +rng.value, yv = y[j];
    rOut.textContent = fmt(yv);
    rng.setAttribute("aria-valuetext", rOut.textContent);
    rowMark.setAttribute("x1", P.l); rowMark.setAttribute("x2", P.l + P.w);
    rowMark.setAttribute("y1", sy(yv)); rowMark.setAttribute("y2", sy(yv));
    while (line.firstChild) line.removeChild(line.firstChild);
    const L = { l: 60, t: 15, w: 440, h: 190 };
    const row = Array.from(z.slice(j * nx, (j + 1) * nx));
    let lo = zmin, hi = zmax;
    if (lo === hi) { lo -= 1; hi += 1; }
    const px = v => L.l + (nx > 1 ? (v - xmin) / (xmax - xmin) : 0.5) * L.w;
    const py = v => L.t + L.h - (v - lo) / (hi - lo) * L.h;
    axes(line, L.l, L.t, L.w, L.h, [xmin, xmax], [lo, hi], labels[0], labels[2]);
    if (lo < 0 && hi > 0) el("line", { x1: L.l, x2: L.l + L.w, y1: py(0), y2: py(0), stroke: "#999", "stroke-dasharray": "3 3" }, null, line);
    el("polyline", { points: row.map((v, i) => px(x[i]) + "," + py(v)).join(" "), fill: "none", stroke: "#0e7c86", "stroke-width": 2 }, null, line);
    row.forEach((v, i) => { const c = el("circle", { cx: px(x[i]), cy: py(v), r: 3, fill: "#0a1e50" }, null, line); el("title", {}, labels[0] + "=" + fmt(x[i]) + ", " + labels[2] + "=" + fmt(v), c); });
    live.textContent = "Showing " + labels[2] + " versus " + labels[0] + " at " + labels[1] + " = " + rOut.textContent + ", range " + fmt(Math.min(...row)) + " to " + fmt(Math.max(...row));
  }
  rng.addEventListener("input", drawLine);
  cChk.addEventListener("change", drawContours);
  cNum.addEventListener("input", drawContours);
  drawLine(); drawContours();
  return details;
}
