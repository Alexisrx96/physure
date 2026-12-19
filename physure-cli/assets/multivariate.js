(() => {
  'use strict';

  const MAX_DIMS = 24;
  const MAX_CLUSTER = 80;
  const MAX_ROWS = 500;
  const PALETTE = ['#102a43', '#0f766e', '#2b6cb0', '#0d9488', '#486581', '#115e59'];

  const safeRun = typeof run === 'object' && run ? run : {};
  const fmt = (v) => (Number.isFinite(v) ? (typeof digits === 'function' ? String(digits(v)) : v.toPrecision(4)) : '—');
  const csvCell = (v) => {
    const s = String(v == null ? '' : v);
    const safe = /^[=+\-@\t\r]/.test(s) ? `'${s}` : s;
    return /[",\n\r]/.test(safe) ? `"${safe.replace(/"/g, '""')}"` : safe;
  };
  const toCsv = (headers, rows) =>
    [headers.map(csvCell).join(','), ...rows.map((r) => r.map(csvCell).join(','))].join('\n');

  function makeSelect(parent, labelText, options, onChange) {
    const wrap = element('label', undefined, 'mv-field');
    wrap.append(element('span', labelText, 'mv-label'));
    const sel = element('select', undefined, 'mv-select');
    options.forEach((opt) => {
      const o = element('option', typeof opt === 'object' ? opt.label : String(opt));
      o.value = typeof opt === 'object' ? String(opt.value) : String(opt);
      sel.append(o);
    });
    sel.addEventListener('change', () => onChange(sel.value));
    wrap.append(sel);
    parent.append(wrap);
    return sel;
  }

  function extractFigureData(svg) {
    const samples = [...svg.querySelectorAll('.sample')].slice(0, MAX_ROWS);
    const names = [...svg.querySelectorAll('g[transform] text:first-child')]
      .slice(0, MAX_DIMS)
      .map((n) => (n.textContent || '').trim() || 'Dim');
    const rows = samples.map((s) =>
      [...s.querySelectorAll('circle')].slice(0, names.length || MAX_DIMS).map((c) => Number(c.dataset.value))
    );
    const dimCount = Math.min(names.length, rows.reduce((m, r) => Math.min(m, r.length), names.length));
    return {
      names: names.slice(0, dimCount),
      rows: rows.map((r) => r.slice(0, dimCount)).filter((r) => r.length === dimCount && r.every(Number.isFinite))
    };
  }

  function computeStats(rows, dims) {
    const n = rows.length;
    const mean = new Array(dims).fill(0);
    for (let i = 0; i < n; i++) for (let j = 0; j < dims; j++) mean[j] += rows[i][j];
    for (let j = 0; j < dims; j++) mean[j] /= Math.max(1, n);

    const cov = Array.from({ length: dims }, () => new Array(dims).fill(0));
    const denom = Math.max(1, n - 1);
    for (let i = 0; i < n; i++) {
      for (let a = 0; a < dims; a++) {
        const da = rows[i][a] - mean[a];
        for (let b = a; b < dims; b++) cov[a][b] += da * (rows[i][b] - mean[b]);
      }
    }
    const sd = new Array(dims).fill(0);
    for (let a = 0; a < dims; a++) {
      for (let b = a; b < dims; b++) {
        cov[a][b] /= denom;
        cov[b][a] = cov[a][b];
      }
      sd[a] = Math.sqrt(Math.max(0, cov[a][a]));
    }
    const corr = Array.from({ length: dims }, (_, a) =>
      Array.from({ length: dims }, (_, b) => (sd[a] > 0 && sd[b] > 0 ? cov[a][b] / (sd[a] * sd[b]) : a === b ? 1 : 0))
    );
    const std = rows.map((r) => r.map((v, j) => (sd[j] > 0 ? (v - mean[j]) / sd[j] : 0)));
    return { mean, sd, cov, corr, std };
  }

  function clusterAgglomerative(stdRows) {
    const n = Math.min(stdRows.length, MAX_CLUSTER);
    if (n < 2) return null;
    const d0 = Array.from({ length: n }, () => new Float64Array(n));
    for (let i = 0; i < n; i++) {
      for (let j = i + 1; j < n; j++) {
        let sum = 0;
        for (let k = 0; k < stdRows[i].length; k++) {
          const diff = stdRows[i][k] - stdRows[j][k];
          sum += diff * diff;
        }
        const dist = Math.sqrt(sum);
        d0[i][j] = d0[j][i] = dist;
      }
    }
    const nodes = Array.from({ length: n }, (_, i) => ({
      id: i, left: null, right: null, height: 0, members: [i]
    }));
    const active = nodes.map((node) => node);
    const merges = [];
    let nextId = n;

    while (active.length > 1) {
      let bi = 0, bj = 1, best = Infinity;
      for (let i = 0; i < active.length; i++) {
        for (let j = i + 1; j < active.length; j++) {
          let sum = 0;
          const ma = active[i].members, mb = active[j].members;
          for (let a = 0; a < ma.length; a++) {
            for (let b = 0; b < mb.length; b++) sum += d0[ma[a]][mb[b]];
          }
          const avg = sum / (ma.length * mb.length);
          if (avg < best) { best = avg; bi = i; bj = j; }
        }
      }
      const left = active[bi], right = active[bj];
      const merged = {
        id: nextId++,
        left,
        right,
        height: best,
        members: left.members.concat(right.members)
      };
      merges.push(merged);
      active.splice(bj, 1);
      active[bi] = merged;
    }

    const order = [];
    (function walk(node) {
      if (!node.left && !node.right) { order.push(node.id); return; }
      walk(node.left);
      walk(node.right);
    })(active[0]);

    return { root: active[0], order, merges, count: n };
  }

  function assignClusters(tree, k) {
    const groups = new Array(tree.count).fill(0);
    const cuts = [tree.root];
    while (cuts.length < k) {
      let idx = -1, maxH = -1;
      for (let i = 0; i < cuts.length; i++) {
        if (cuts[i].left && cuts[i].height > maxH) { maxH = cuts[i].height; idx = i; }
      }
      if (idx < 0) break;
      const node = cuts.splice(idx, 1)[0];
      cuts.push(node.left, node.right);
    }
    cuts.forEach((c, gi) => c.members.forEach((m) => { groups[m] = gi; }));
    return groups;
  }

  function renderDendrogram(container, tree, k) {
    container.textContent = '';
    const groups = assignClusters(tree, k);
    const n = tree.count;
    const w = Math.max(460, n * 14 + 70);
    const h = 240;
    const pad = { l: 46, r: 16, t: 16, b: 38 };
    const maxH = Math.max(1e-9, tree.root.height);
    const xPos = new Map();
    tree.order.forEach((leafId, idx) => {
      xPos.set(leafId, pad.l + ((idx + 0.5) / n) * (w - pad.l - pad.r));
    });
    const yScale = (val) => h - pad.b - (val / maxH) * (h - pad.t - pad.b);

    const svg = graphic('svg', {
      viewBox: `0 0 ${w} ${h}`,
      class: 'mv-svg',
      role: 'img',
      'aria-label': `Agglomerative dendrogram for ${n} standardized samples with ${k} clusters`
    });

    for (let t = 0; t <= 4; t++) {
      const val = (maxH * t) / 4;
      const y = yScale(val);
      svg.append(graphic('line', { x1: pad.l, y1: y, x2: w - pad.r, y2: y, class: 'mv-gridline' }));
      const lbl = graphic('text', { x: pad.l - 6, y: y + 3, 'text-anchor': 'end', class: 'mv-axis' });
      lbl.textContent = fmt(val);
      svg.append(lbl);
    }

    function drawNode(node) {
      if (!node.left) return { x: xPos.get(node.id), y: yScale(0), g: groups[node.id] };
      const l = drawNode(node.left);
      const r = drawNode(node.right);
      const y = yScale(node.height);
      const same = l.g === r.g && l.g >= 0;
      const color = same ? PALETTE[l.g % PALETTE.length] : '#627d98';
      const path = graphic('path', {
        d: `M${l.x},${l.y} V${y} H${r.x} V${r.y}`,
        fill: 'none',
        stroke: color,
        'stroke-width': same ? '1.8' : '1.2'
      });
      svg.append(path);
      return { x: (l.x + r.x) / 2, y, g: same ? l.g : -1 };
    }
    drawNode(tree.root);

    tree.order.forEach((leafId) => {
      const x = xPos.get(leafId);
      const g = groups[leafId];
      const t = graphic('text', {
        x,
        y: h - pad.b + 12,
        'text-anchor': 'middle',
        fill: PALETTE[g % PALETTE.length],
        class: 'mv-leaf'
      });
      t.textContent = String(leafId + 1);
      svg.append(t);
    });

    container.append(svg);
    return groups;
  }

  function paretoIndices(rows, xi, yi, dirX, dirY) {
    const sx = dirX === 'max' ? 1 : -1;
    const sy = dirY === 'max' ? 1 : -1;
    const efficient = new Array(rows.length).fill(true);
    for (let i = 0; i < rows.length; i++) {
      const ax = rows[i][xi] * sx, ay = rows[i][yi] * sy;
      for (let j = 0; j < rows.length; j++) {
        if (i === j) continue;
        const bx = rows[j][xi] * sx, by = rows[j][yi] * sy;
        if (bx >= ax && by >= ay && (bx > ax || by > ay)) {
          efficient[i] = false;
          break;
        }
      }
    }
    return efficient;
  }

  function renderPareto(container, names, rows, xi, yi, dirX, dirY) {
    container.textContent = '';
    const eff = paretoIndices(rows, xi, yi, dirX, dirY);
    const xs = rows.map((r) => r[xi]), ys = rows.map((r) => r[yi]);
    let minX = Math.min(...xs), maxX = Math.max(...xs);
    let minY = Math.min(...ys), maxY = Math.max(...ys);
    if (minX === maxX) { minX -= 1; maxX += 1; }
    if (minY === maxY) { minY -= 1; maxY += 1; }

    const w = 440, h = 230, pad = { l: 54, r: 18, t: 16, b: 36 };
    const sx = (v) => pad.l + ((v - minX) / (maxX - minX)) * (w - pad.l - pad.r);
    const sy = (v) => h - pad.b - ((v - minY) / (maxY - minY)) * (h - pad.t - pad.b);

    const svg = graphic('svg', {
      viewBox: `0 0 ${w} ${h}`,
      class: 'mv-svg',
      role: 'img',
      'aria-label': `Pareto front for ${names[xi]} (${dirX}) vs ${names[yi]} (${dirY})`
    });

    svg.append(graphic('rect', {
      x: pad.l, y: pad.t, width: w - pad.l - pad.r, height: h - pad.t - pad.b, class: 'mv-frame'
    }));

    const frontPts = rows
      .map((r, i) => ({ i, x: r[xi], y: r[yi] }))
      .filter((p) => eff[p.i])
      .sort((a, b) => (a.x - b.x) || (a.y - b.y));

    if (frontPts.length > 1) {
      svg.append(graphic('polyline', {
        points: frontPts.map((p) => `${sx(p.x)},${sy(p.y)}`).join(' '),
        class: 'mv-front-line'
      }));
    }

    rows.forEach((r, i) => {
      const c = graphic('circle', {
        cx: sx(r[xi]),
        cy: sy(r[yi]),
        r: eff[i] ? 4.5 : 3,
        class: eff[i] ? 'mv-pt-pareto' : 'mv-pt-dom',
        tabindex: '0',
        role: 'graphics-symbol',
        'aria-label': `Sample ${i + 1}: ${names[xi]} ${fmt(r[xi])}, ${names[yi]} ${fmt(r[yi])}${eff[i] ? ', Pareto efficient' : ''}`
      });
      svg.append(c);
    });

    const xl = graphic('text', { x: (pad.l + w - pad.r) / 2, y: h - 8, 'text-anchor': 'middle', class: 'mv-axis' });
    xl.textContent = `${names[xi]} (${dirX})`;
    svg.append(xl);
    const yl = graphic('text', {
      x: 14, y: (pad.t + h - pad.b) / 2, 'text-anchor': 'middle',
      transform: `rotate(-90 14 ${(pad.t + h - pad.b) / 2})`, class: 'mv-axis'
    });
    yl.textContent = `${names[yi]} (${dirY})`;
    svg.append(yl);

    container.append(svg);

    const effCount = eff.filter(Boolean).length;
    container.append(element('p', `${effCount} of ${rows.length} samples are Pareto-efficient (tied duplicates included).`, 'mv-note'));

    const wrap = element('div', undefined, 'mv-scroll');
    const tbl = element('table', undefined, 'mv-table');
    const thead = element('thead');
    const hrow = element('tr');
    ['Sample', names[xi], names[yi], 'Status'].forEach((t) => hrow.append(element('th', t)));
    thead.append(hrow);
    tbl.append(thead);

    const tbody = element('tbody');
    rows.slice(0, 60).forEach((r, i) => {
      const tr = element('tr', undefined, eff[i] ? 'mv-row-pareto' : undefined);
      tr.append(element('td', String(i + 1)));
      tr.append(element('td', fmt(r[xi])));
      tr.append(element('td', fmt(r[yi])));
      tr.append(element('td', eff[i] ? 'Efficient' : 'Dominated', eff[i] ? 'mv-badge' : undefined));
      tbody.append(tr);
    });
    tbl.append(tbody);
    wrap.append(tbl);
    container.append(wrap);
    return eff;
  }

  function renderCovariance(container, names, stats, mode) {
    container.textContent = '';
    const mat = mode === 'corr' ? stats.corr : stats.cov;
    const maxAbs = Math.max(1e-12, ...mat.flat().map(Math.abs));
    const wrap = element('div', undefined, 'mv-scroll');
    const tbl = element('table', undefined, 'mv-table mv-matrix');
    const thead = element('thead');
    const hr = element('tr');
    hr.append(element('th', mode === 'corr' ? 'Corr' : 'Cov'));
    names.forEach((n) => hr.append(element('th', n)));
    thead.append(hr);
    tbl.append(thead);

    const tbody = element('tbody');
    names.forEach((n, i) => {
      const tr = element('tr');
      tr.append(element('th', n));
      names.forEach((_, j) => {
        const v = mat[i][j];
        const td = element('td', fmt(v));
        const alpha = Math.min(0.45, (Math.abs(v) / maxAbs) * 0.45);
        td.style.backgroundColor = v >= 0 ? `rgba(15, 118, 110, ${alpha.toFixed(2)})` : `rgba(16, 42, 67, ${alpha.toFixed(2)})`;
        tr.append(td);
      });
      tbody.append(tr);
    });
    tbl.append(tbody);
    wrap.append(tbl);
    container.append(wrap);
  }

  function attachMultivariatePanel(figure, svg, figIndex) {
    const d = panel('Multivariate clustering, Pareto front & covariance');
    d.classList.add('mv-panel');
    figure.append(d);

    d.addEventListener('toggle', () => {
      if (!d.open || d.children.length > 1) return;
      const { names, rows } = extractFigureData(svg);
      if (names.length < 2 || rows.length < 2) {
        d.append(element('p', 'Insufficient numeric dimensions or samples for multivariate diagnostics.', 'mv-note'));
        return;
      }

      const stats = computeStats(rows, names.length);
      const body = element('div', undefined, 'mv-body');
      d.append(body);

      // 1. Hierarchical clustering
      const cSec = element('section', undefined, 'mv-section');
      cSec.append(element('h4', 'Agglomerative clustering (standardized)', 'mv-heading'));
      const cBar = element('div', undefined, 'mv-controls');
      const cView = element('div', undefined, 'mv-view');
      const tree = clusterAgglomerative(stats.std);
      let curK = Math.min(3, tree ? tree.count : 2);
      let lastGroups = [];
      if (tree) {
        if (rows.length > MAX_CLUSTER) {
          cSec.append(element('p', `Capped at first ${MAX_CLUSTER} of ${rows.length} samples for clustering.`, 'mv-note'));
        }
        const kOpts = [2, 3, 4, 5, 6].filter((k) => k <= tree.count);
        const kSel = makeSelect(cBar, 'Clusters', kOpts, (v) => {
          curK = Number(v);
          lastGroups = renderDendrogram(cView, tree, curK);
        });
        kSel.value = String(curK);
        lastGroups = renderDendrogram(cView, tree, curK);
      }
      cSec.append(cBar, cView);
      body.append(cSec);

      // 2. Pareto front
      const pSec = element('section', undefined, 'mv-section');
      pSec.append(element('h4', 'Pareto front exploration', 'mv-heading'));
      const pBar = element('div', undefined, 'mv-controls');
      const pView = element('div', undefined, 'mv-view');
      const dimOpts = names.map((label, value) => ({ label, value }));
      let xi = 0, yi = 1, dirX = 'min', dirY = 'min';
      let lastEff = [];
      const refreshPareto = () => { lastEff = renderPareto(pView, names, rows, xi, yi, dirX, dirY); };
      makeSelect(pBar, 'X axis', dimOpts, (v) => { xi = Number(v); refreshPareto(); });
      makeSelect(pBar, 'X goal', ['min', 'max'], (v) => { dirX = v; refreshPareto(); });
      const ySel = makeSelect(pBar, 'Y axis', dimOpts, (v) => { yi = Number(v); refreshPareto(); });
      ySel.value = '1';
      makeSelect(pBar, 'Y goal', ['min', 'max'], (v) => { dirY = v; refreshPareto(); });
      pSec.append(pBar, pView);
      refreshPareto();
      body.append(pSec);

      // 3. Covariance diagnostics
      const vSec = element('section', undefined, 'mv-section');
      vSec.append(element('h4', 'Covariance & correlation diagnostics', 'mv-heading'));
      const vBar = element('div', undefined, 'mv-controls');
      const vView = element('div', undefined, 'mv-view');
      makeSelect(vBar, 'Matrix', [
        { label: 'Correlation', value: 'corr' },
        { label: 'Covariance', value: 'cov' }
      ], (v) => renderCovariance(vView, names, stats, v));
      vSec.append(vBar, vView);
      renderCovariance(vView, names, stats, 'corr');
      body.append(vSec);

      // 4. CSV export
      const eBar = element('div', undefined, 'mv-controls');
      eBar.append(action('Export multivariate CSV', () => {
        const headers = ['Sample', ...names, 'Cluster', 'ParetoEfficient'];
        const out = rows.map((r, i) => [
          i + 1,
          ...r,
          i < lastGroups.length ? lastGroups[i] + 1 : '',
          lastEff[i] ? 'yes' : 'no'
        ]);
        save(`multivariate-${figIndex + 1}.csv`, 'text/csv;charset=utf-8', toCsv(headers, out));
      }));
      body.append(eBar);
    });
  }

  function attachSensitivityMatrix() {
    const results = Array.isArray(safeRun.results) ? safeRun.results : [];
    const withPartials = results.filter((r) => Array.isArray(r?.partials) && r.partials.length > 0);
    if (!withPartials.length) return;

    const inputMap = new Map();
    (Array.isArray(safeRun.inputs) ? safeRun.inputs : []).forEach((inp) => {
      if (inp?.name) inputMap.set(inp.name, inp);
    });
    results.forEach((r) => {
      if (r?.name && !inputMap.has(r.name)) inputMap.set(r.name, r);
    });

    const inputNames = [];
    const seen = new Set();
    withPartials.forEach((r) => {
      r.partials.forEach((p) => {
        if (p?.input && !seen.has(p.input) && inputNames.length < MAX_DIMS) {
          seen.add(p.input);
          inputNames.push(p.input);
        }
      });
    });
    if (!inputNames.length) return;

    const host = document.querySelector('#review, #calculations, #overview') || document.body;
    const d = panel('Multi-output sensitivity matrix');
    d.classList.add('mv-panel');
    host.append(d);

    d.addEventListener('toggle', () => {
      if (!d.open || d.children.length > 1) return;
      const body = element('div', undefined, 'mv-body');
      const bar = element('div', undefined, 'mv-controls');
      const view = element('div', undefined, 'mv-view');
      let mode = 'norm';

      const render = () => {
        view.textContent = '';
        const wrap = element('div', undefined, 'mv-scroll');
        const tbl = element('table', undefined, 'mv-table mv-matrix');
        const thead = element('thead');
        const hr = element('tr');
        hr.append(element('th', 'Output \\ Input'));
        inputNames.forEach((name) => {
          const inp = inputMap.get(name);
          hr.append(element('th', inp?.unit ? `${name} (${inp.unit})` : name));
        });
        thead.append(hr);
        tbl.append(thead);

        const tbody = element('tbody');
        withPartials.slice(0, MAX_DIMS).forEach((res) => {
          const tr = element('tr');
          tr.append(element('th', res.unit ? `${res.name} (${res.unit})` : (res.name || `Line ${res.line}`)));
          const pMap = new Map(res.partials.map((p) => [p.input, p]));
          inputNames.forEach((inName) => {
            const p = pMap.get(inName);
            if (!p || !Number.isFinite(Number(p.value))) {
              tr.append(element('td', '—'));
              return;
            }
            const raw = Number(p.value);
            const inp = inputMap.get(inName);
            const xVal = Number(inp?.value);
            const yVal = Number(res.value);
            const norm = Number.isFinite(xVal) && Number.isFinite(yVal) && yVal !== 0 ? (raw * xVal) / yVal : NaN;
            const unitStr = p.unit || (res.unit && inp?.unit ? `${res.unit}/${inp.unit}` : '');
            const text = mode === 'norm'
              ? (Number.isFinite(norm) ? `${fmt(norm)} (1)` : '—')
              : `${fmt(raw)}${unitStr ? ` ${unitStr}` : ''}`;
            const td = element('td', text);
            if (mode === 'norm' && Number.isFinite(norm)) {
              const a = Math.min(0.45, Math.min(1, Math.abs(norm) / 2) * 0.45);
              td.style.backgroundColor = norm >= 0 ? `rgba(15, 118, 110, ${a.toFixed(2)})` : `rgba(16, 42, 67, ${a.toFixed(2)})`;
            }
            tr.append(td);
          });
          tbody.append(tr);
        });
        tbl.append(tbody);
        wrap.append(tbl);
        view.append(wrap);
      };

      makeSelect(bar, 'Coefficients', [
        { label: 'Normalized elasticity (∂y/∂x · x/y, dimensionless)', value: 'norm' },
        { label: 'Local partial (∂y/∂x, with units)', value: 'raw' }
      ], (v) => { mode = v; render(); });

      bar.append(action('Export sensitivity CSV', () => {
        const headers = ['Output', 'OutputUnit', 'Input', 'InputUnit', 'Partial', 'PartialUnit', 'Normalized'];
        const out = [];
        withPartials.forEach((res) => {
          res.partials.forEach((p) => {
            const inp = inputMap.get(p.input);
            const raw = Number(p.value);
            const norm = Number.isFinite(Number(inp?.value)) && Number.isFinite(Number(res.value)) && Number(res.value) !== 0
              ? (raw * Number(inp.value)) / Number(res.value) : '';
            out.push([res.name || '', res.unit || '', p.input || '', inp?.unit || '', raw, p.unit || '', norm]);
          });
        });
        save('sensitivity-matrix.csv', 'text/csv;charset=utf-8', toCsv(headers, out));
      }));

      body.append(bar, view);
      d.append(body);
      render();
    });
  }

  let figIdx = 0;
  document.querySelectorAll('figure').forEach((fig) => {
    const svg = fig.querySelector('svg');
    if (svg && svg.querySelector('.sample')) attachMultivariatePanel(fig, svg, figIdx++);
  });
  attachSensitivityMatrix();
})();
