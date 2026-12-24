function renderRelationships(container, headers, rows) {
  if (!container || !Array.isArray(headers) || !Array.isArray(rows)) return null;
  const NS = 'http://www.w3.org/2000/svg';
  const INK = '#0f1e36', TEAL = '#0d9488', WHITE = '#ffffff', MAX_PTS = 1200;
  const n = Math.min(headers.length, 24);
  const cols = headers.slice(0, n).map(h => String(h));
  const el = (tag, css, text) => {
    const node = document.createElement(tag);
    if (css) node.style.cssText = css;
    if (text !== undefined) node.textContent = text;
    return node;
  };
  const svgEl = (tag, attrs, text) => {
    const node = document.createElementNS(NS, tag);
    for (const k in attrs) node.setAttribute(k, String(attrs[k]));
    if (text !== undefined) node.textContent = text;
    return node;
  };
  const fmt = v => (Math.abs(v) >= 1e4 || (v !== 0 && Math.abs(v) < 1e-2)) ? v.toExponential(1) : Number(v.toPrecision(4)).toString();
  const pearson = (a, b) => {
    let c = 0, sx = 0, sy = 0;
    for (let k = 0; k < rows.length; k++) {
      const r = rows[k], x = r && r[a], y = r && r[b];
      if (Number.isFinite(x) && Number.isFinite(y)) { c++; sx += x; sy += y; }
    }
    if (c < 2 || rows.every(r => r[a] === rows[0][a]) || rows.every(r => r[b] === rows[0][b])) return undefined;
    const mx = sx / c, my = sy / c;
    let sxx = 0, syy = 0, sxy = 0;
    for (let k = 0; k < rows.length; k++) {
      const r = rows[k], x = r && r[a], y = r && r[b];
      if (Number.isFinite(x) && Number.isFinite(y)) {
        const dx = x - mx, dy = y - my;
        sxx += dx * dx; syy += dy * dy; sxy += dx * dy;
      }
    }
    return (sxx <= 0 || syy <= 0) ? undefined : Math.max(-1, Math.min(1, sxy / (Math.sqrt(sxx) * Math.sqrt(syy))));
  };
  const details = el('details', `border:1px solid #cbd5e1;border-radius:6px;background:${WHITE};color:${INK};font:13px/1.4 system-ui,sans-serif;margin:12px 0;padding:8px 12px;`);
  const summary = el('summary', `cursor:pointer;font-weight:600;color:${INK};padding:4px 0;`, 'Correlations and scatterplot');
  details.appendChild(summary);
  if (n < 2 || rows.length < 2) {
    details.appendChild(el('p', 'margin:8px 0;color:#475569;', 'At least 2 axes and 2 numeric rows are required.'));
    container.appendChild(details);
    return details;
  }
  if (headers.length > n) details.append(el("p", "", "First 24 axes shown."));
  const mat = Array.from({ length: n }, () => Array(n));
  for (let i = 0; i < n; i++) for (let j = i; j < n; j++) mat[i][j] = mat[j][i] = pearson(i, j);
  const body = el('div', 'display:flex;flex-wrap:wrap;gap:16px;align-items:flex-start;margin-top:10px;');
  const mapWrap = el('div', 'overflow-x:auto;max-width:100%;flex:1.35 1 340px;');
  const table = el('table', 'border-collapse:collapse;font-size:11px;');
  const thead = document.createElement('tr');
  thead.appendChild(el('th', 'padding:4px;'));
  cols.forEach(c => thead.appendChild(el('th', `padding:4px 6px;color:${INK};max-width:85px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;`, c)));
  table.appendChild(thead);
  const btns = [];
  let ix = 0, iy = 1;
  const selX = el('select', `border:1px solid ${INK};border-radius:4px;padding:3px 6px;color:${INK};background:${WHITE};`);
  const selY = el('select', `border:1px solid ${INK};border-radius:4px;padding:3px 6px;color:${INK};background:${WHITE};`);
  cols.forEach((c, idx) => {
    const ox = el('option', '', c); ox.value = String(idx); selX.appendChild(ox);
    const oy = el('option', '', c); oy.value = String(idx); selY.appendChild(oy);
  });
  const meta = el('div', `font-size:12px;color:${INK};margin:6px 0;`);
  const svg = svgEl('svg', { viewBox: '0 0 420 280', role: 'img', 'aria-label': 'Scatterplot' });
  svg.style.cssText = `width:100%;height:auto;max-width:520px;display:block;background:${WHITE};border:1px solid #cbd5e1;border-radius:4px;`;
  const ellipse = el('input'); ellipse.type='checkbox';
  const option = el('label', 'display:flex;align-items:center;gap:5px;');
  option.append(ellipse, '95% normal covariance ellipse');
  const draw = () => {
    selX.value = String(ix); selY.value = String(iy);
    btns.forEach(({ b, r, c }) => { b.style.outline = (c === ix && r === iy) ? `2px solid ${TEAL}` : 'none'; b.style.outlineOffset = '-2px'; });
    svg.replaceChildren();
    const pts = [];
    let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
    for (let k = 0; k < rows.length; k++) {
      const row = rows[k], x = row && row[ix], y = row && row[iy];
      if (Number.isFinite(x) && Number.isFinite(y)) {
        pts.push([x, y]);
        if (x < minX) minX = x; if (x > maxX) maxX = x;
        if (y < minY) minY = y; if (y > maxY) maxY = y;
      }
    }
    const rVal = mat[iy][ix];
    const step = Math.max(1, Math.ceil(pts.length / MAX_PTS));
    const shown = Math.ceil(pts.length / step);
    meta.textContent = `r = ${rVal === undefined ? 'undefined' : rVal.toFixed(3)} | n = ${pts.length}${step > 1 ? ` (showing ${shown})` : ''}`;
    if (!pts.length) {
      svg.appendChild(svgEl('text', { x: 210, y: 140, 'text-anchor': 'middle', fill: INK, 'font-size': 12 }, 'No finite data pairs'));
      return;
    }
    if (minX === maxX) { const d = Math.abs(minX) * 0.1 || 1; minX -= d; maxX += d; }
    if (minY === maxY) { const d = Math.abs(minY) * 0.1 || 1; minY -= d; maxY += d; }
    if (ellipse.checked) {
      const bounds=covarianceEllipse(pts, x=>{minX=Math.min(minX,x);maxX=Math.max(maxX,x);return x;},
        y=>{minY=Math.min(minY,y);maxY=Math.max(maxY,y);return y;});
      meta.textContent+=bounds?' · Normal model for the observations, fitted to all pairs':' · Ellipse unavailable for this sample';
    }
    const L = 56, T = 16, W = 346, H = 220;
    const sx = x => L + ((x - minX) / (maxX - minX)) * W;
    const sy = y => T + H - ((y - minY) / (maxY - minY)) * H;
    svg.appendChild(svgEl('rect', { x: L, y: T, width: W, height: H, fill: WHITE, stroke: '#cbd5e1' }));
    if (ellipse.checked) {
      const d=covarianceEllipse(pts,sx,sy);
      if(d)svg.appendChild(svgEl('path',{d,fill:'#fee3b8','fill-opacity':0.4,stroke:'#b35417','stroke-width':1.5}));
    }
    if (minX < 0 && maxX > 0) svg.appendChild(svgEl('line', { x1: sx(0), y1: T, x2: sx(0), y2: T + H, stroke: '#cbd5e1', 'stroke-dasharray': '3,3' }));
    if (minY < 0 && maxY > 0) svg.appendChild(svgEl('line', { x1: L, y1: sy(0), x2: L + W, y2: sy(0), stroke: '#cbd5e1', 'stroke-dasharray': '3,3' }));
    for (let k = 0; k < pts.length; k += step) {
      svg.appendChild(svgEl('circle', { cx: sx(pts[k][0]).toFixed(1), cy: sy(pts[k][1]).toFixed(1), r: 2.5, fill: TEAL, 'fill-opacity': 0.72 }));
    }
    [[L, T + H + 14, 'start', fmt(minX)], [L + W / 2, T + H + 14, 'middle', fmt((minX + maxX) / 2)], [L + W, T + H + 14, 'end', fmt(maxX)],
     [L - 6, T + H, 'end', fmt(minY)], [L - 6, T + H / 2 + 3, 'end', fmt((minY + maxY) / 2)], [L - 6, T + 8, 'end', fmt(maxY)]].forEach(([x, y, a, t]) => {
      svg.appendChild(svgEl('text', { x, y, 'text-anchor': a, fill: INK, 'font-size': 10 }, t));
    });
    svg.appendChild(svgEl('text', { x: L + W / 2, y: 274, 'text-anchor': 'middle', fill: INK, 'font-size': 11, 'font-weight': 600 }, cols[ix]));
    svg.appendChild(svgEl('text', { x: 14, y: T + H / 2, 'text-anchor': 'middle', fill: INK, 'font-size': 11, 'font-weight': 600, transform: `rotate(-90 14 ${T + H / 2})` }, cols[iy]));
  };
  for (let i = 0; i < n; i++) {
    const tr = document.createElement('tr');
    tr.appendChild(el('th', `padding:4px 6px;text-align:right;color:${INK};max-width:90px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;`, cols[i]));
    for (let j = 0; j < n; j++) {
      const td = el('td', 'padding:1px;'), v = mat[i][j];
      const bg = v === undefined ? '#f1f5f9' : v >= 0 ? `rgba(13,148,136,${(0.12 + 0.78 * v).toFixed(2)})` : `rgba(15,30,54,${(0.12 + 0.78 * -v).toFixed(2)})`;
      const fg = v === undefined ? '#64748b' : Math.abs(v) > 0.55 ? WHITE : INK;
      const b = el('button', `padding:0;width:46px;height:28px;border:0;border-radius:2px;cursor:pointer;font:11px system-ui,sans-serif;background:${bg};color:${fg};`, v === undefined ? '—' : v.toFixed(2));
      b.type = 'button';
      b.title = `${cols[j]} vs ${cols[i]}: ${v === undefined ? 'undefined' : v.toFixed(3)}`;
      b.addEventListener('click', () => { ix = j; iy = i; draw(); });
      btns.push({ b, r: i, c: j });
      td.appendChild(b); tr.appendChild(td);
    }
    table.appendChild(tr);
  }
  mapWrap.appendChild(table);
  const plotWrap = el('div', 'flex:1 1 320px;min-width:260px;');
  const ctrls = el('div', 'display:flex;flex-wrap:wrap;gap:8px;align-items:center;margin-bottom:6px;');
  const lx = el('label', 'display:inline-flex;gap:4px;align-items:center;', 'X:'); lx.appendChild(selX);
  const ly = el('label', 'display:inline-flex;gap:4px;align-items:center;', 'Y:'); ly.appendChild(selY);
  selX.addEventListener('change', () => { ix = Number(selX.value); draw(); });
  selY.addEventListener('change', () => { iy = Number(selY.value); draw(); });
  ellipse.onchange=draw;
  ctrls.append(lx, ly, option);
  plotWrap.append(ctrls, meta, svg);
  body.append(mapWrap, plotWrap);
  details.appendChild(body);
  container.appendChild(details);
  draw();
  return details;
}


function covarianceEllipse(points, scaleX, scaleY) {
  if (
    !Array.isArray(points) ||
    points.length < 3 ||
    typeof scaleX !== 'function' ||
    typeof scaleY !== 'function'
  ) {
    return null;
  }

  const n = points.length;
  let sumX = 0;
  let sumY = 0;

  for (let i = 0; i < n; i++) {
    const p = points[i];
    if (
      !Array.isArray(p) ||
      p.length < 2 ||
      typeof p[0] !== 'number' ||
      typeof p[1] !== 'number' ||
      !Number.isFinite(p[0]) ||
      !Number.isFinite(p[1])
    ) {
      return null;
    }
    sumX += p[0];
    sumY += p[1];
  }

  const mx = sumX / n;
  const my = sumY / n;
  if (!Number.isFinite(mx) || !Number.isFinite(my)) {
    return null;
  }

  let sxx = 0;
  let syy = 0;
  let sxy = 0;
  for (let i = 0; i < n; i++) {
    const dx = points[i][0] - mx;
    const dy = points[i][1] - my;
    sxx += dx * dx;
    syy += dy * dy;
    sxy += dx * dy;
  }

  const dof = n - 1;
  const cxx = sxx / dof;
  const cyy = syy / dof;
  const cxy = sxy / dof;

  const tr = cxx + cyy;
  const det = cxx * cyy - cxy * cxy;
  if (
    !Number.isFinite(tr) ||
    !Number.isFinite(det) ||
    cxx <= 0 ||
    cyy <= 0 ||
    det <= 1e-12 * cxx * cyy
  ) {
    return null;
  }

  // Cholesky factor L of unbiased sample covariance (Sigma = L * L^T).
  const l11 = Math.sqrt(cxx);
  const l21 = cxy / l11;
  const l22Sq = cyy - l21 * l21;
  if (!(l22Sq > 0) || !Number.isFinite(l22Sq)) {
    return null;
  }
  const l22 = Math.sqrt(l22Sq);

  // 95% bivariate normal radius: sqrt(chi2_2(0.95)) = sqrt(-2 * ln(0.05)).
  const k = Math.sqrt(-2 * Math.log(0.05));
  const segments = 96;
  const step = (2 * Math.PI) / segments;
  const cmds = new Array(segments);

  for (let i = 0; i < segments; i++) {
    const theta = i * step;
    const u = k * Math.cos(theta);
    const v = k * Math.sin(theta);
    const px = scaleX(mx + l11 * u);
    const py = scaleY(my + l21 * u + l22 * v);
    if (
      typeof px !== 'number' ||
      typeof py !== 'number' ||
      !Number.isFinite(px) ||
      !Number.isFinite(py)
    ) {
      return null;
    }
    cmds[i] = (i === 0 ? 'M' : 'L') + px + ' ' + py;
  }

  return cmds.join('') + 'Z';
}
