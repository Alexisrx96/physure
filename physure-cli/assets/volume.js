(function volumeViewer() {
  'use strict';

  const MAX_DIM = 40;
  const MAX_TRIS = 60000;
  const MAX_VOL_PTS = 24000;
  const PI = Math.PI;

  const sourceLink = document.querySelector('#source a[download]');
  const calcSection = document.querySelector('#calculations');
  if (!sourceLink || !sourceLink.href || !calcSection || typeof decode64 !== 'function') return;

  const parts = sourceLink.href.split(',');
  if (parts.length < 2) return;
  let source = '';
  try { source = decode64(parts[1]); } catch { return; }

  const directive = source.match(/^# @volume:[ \t]*(.*)$/m);
  if (!directive) return;

  const section = element('section', '', 'pv-section');
  section.id = 'volume';
  section.setAttribute('aria-label', 'Volumetric viewer');
  section.append(element('h2', 'Volumetric field'));
  calcSection.before(section);

  function readGrid(n) {
    const iframe = document.querySelector('#figure-' + n + ' iframe');
    if (!iframe || !iframe.src) return null;
    const srcParts = iframe.src.split(',');
    if (srcParts.length < 2) return null;
    let html = '';
    try { html = decode64(srcParts[1]); } catch { return null; }
    const meta = html.match(/<script id="physure-grid" type="application\/json">([^<]+)/);
    if (!meta) return null;
    let parsed;
    try { parsed = JSON.parse(meta[1]); } catch { return null; }
    if (!Array.isArray(parsed) || parsed.length !== 3) return null;
    const [x, y, z] = parsed;
    if (!Array.isArray(x) || !Array.isArray(y) || !Array.isArray(z)) return null;
    if (x.length < 2 || y.length < 2 || z.length !== x.length * y.length) return null;
    if (!x.every(Number.isFinite) || !y.every(Number.isFinite) || !z.every(Number.isFinite)) return null;
    const labels = [...html.matchAll(/<em style="color:#64748b">\(([^<]+)\)<\/em>/g)].map(m => m[1]);
    if (labels.length !== 3) return null;
    return { x, y, z, labels, title: String(iframe.title || ('Figure ' + n)), n };
  }

  const rawIds = directive[1].trim().split(/\s+/).filter(Boolean);
  const validIds = rawIds.length > 1 && rawIds.every(id => /^[1-9]\d*$/.test(id));
  const uniqueIds = validIds ? [...new Set(rawIds)] : [];
  const frames = uniqueIds.map(readGrid);
  const first = frames[0];
  const sameArr = (a, b) => a.length === b.length && a.every((v, i) => v === b[i]);

  if (!first || frames.some(f => !f || !sameArr(f.labels, first.labels) || !sameArr(f.x, first.x) || !sameArr(f.y, first.y))) {
    section.append(element('p', 'Specify two or more surface figure numbers with identical grids and axis units.', 'pv-error'));
    return;
  }

  // Downsample X/Y/K if needed to cap memory and CPU/GPU work
  function sampleIndices(len, maxLen) {
    if (len <= maxLen) return Array.from({ length: len }, (_, i) => i);
    const out = [];
    for (let i = 0; i < maxLen; i++) out.push(Math.round((i * (len - 1)) / (maxLen - 1)));
    return out;
  }

  const ix = sampleIndices(first.x.length, MAX_DIM);
  const iy = sampleIndices(first.y.length, MAX_DIM);
  const ik = sampleIndices(frames.length, MAX_DIM);
  const nx = ix.length;
  const ny = iy.length;
  const nz = ik.length;
  const xCoords = ix.map(i => first.x[i]);
  const yCoords = iy.map(i => first.y[i]);
  const zCoords = ik.map(i => i);
  const labels = first.labels;
  const downsampled = nx < first.x.length || ny < first.y.length || nz < frames.length;

  const field = new Float32Array(nx * ny * nz);
  let vMin = Infinity;
  let vMax = -Infinity;
  const origNx = first.x.length;
  for (let k = 0; k < nz; k++) {
    const srcZ = frames[ik[k]].z;
    for (let j = 0; j < ny; j++) {
      const rowOff = iy[j] * origNx;
      for (let i = 0; i < nx; i++) {
        const val = srcZ[rowOff + ix[i]];
        field[(k * ny + j) * nx + i] = val;
        if (val < vMin) vMin = val;
        if (val > vMax) vMax = val;
      }
    }
  }
  const vSpan = vMax - vMin || 1;
  const fmt = typeof digits === 'function' ? digits : (v => Number(v).toPrecision(4));

  // Viridis colorblind-safe LUT (256 x RGB 0..255)
  const VIRIDIS_STOPS = [
    [68, 1, 84], [72, 40, 120], [62, 74, 137], [49, 104, 142],
    [38, 130, 142], [31, 158, 137], [53, 183, 121], [109, 205, 89],
    [180, 222, 44], [253, 231, 37]
  ];
  function viridis(t) {
    const c = Math.max(0, Math.min(1, t)) * (VIRIDIS_STOPS.length - 1);
    const i = Math.min(VIRIDIS_STOPS.length - 2, Math.floor(c));
    const f = c - i;
    const a = VIRIDIS_STOPS[i];
    const b = VIRIDIS_STOPS[i + 1];
    return [
      Math.round(a[0] + (b[0] - a[0]) * f),
      Math.round(a[1] + (b[1] - a[1]) * f),
      Math.round(a[2] + (b[2] - a[2]) * f)
    ];
  }

  // Normalized coordinates [-1, 1]
  const xMin = xCoords[0], xMax = xCoords[nx - 1], xSpan = xMax - xMin || 1;
  const yMin = yCoords[0], yMax = yCoords[ny - 1], ySpan = yMax - yMin || 1;
  const zMin = zCoords[0], zMax = zCoords[nz - 1], zSpan = zMax - zMin || 1;
  const normX = i => ((xCoords[i] - xMin) / xSpan) * 2 - 1;
  const normY = j => ((yCoords[j] - yMin) / ySpan) * 2 - 1;
  const normZ = k => ((zCoords[k] - zMin) / zSpan) * 2 - 1;

  function sampleField(u, v, w) {
    const fx = Math.max(0, Math.min(1, (u + 1) * 0.5)) * (nx - 1);
    const fy = Math.max(0, Math.min(1, (v + 1) * 0.5)) * (ny - 1);
    const fz = Math.max(0, Math.min(1, (w + 1) * 0.5)) * (nz - 1);
    const i0 = Math.min(nx - 2, Math.floor(fx)), i1 = i0 + 1, tx = fx - i0;
    const j0 = Math.min(ny - 2, Math.floor(fy)), j1 = j0 + 1, ty = fy - j0;
    const k0 = Math.min(nz - 2, Math.floor(fz)), k1 = k0 + 1, tz = fz - k0;
    const at = (i, j, k) => field[(k * ny + j) * nx + i];
    const c00 = at(i0, j0, k0) * (1 - tx) + at(i1, j0, k0) * tx;
    const c10 = at(i0, j1, k0) * (1 - tx) + at(i1, j1, k0) * tx;
    const c01 = at(i0, j0, k1) * (1 - tx) + at(i1, j0, k1) * tx;
    const c11 = at(i0, j1, k1) * (1 - tx) + at(i1, j1, k1) * tx;
    const c0 = c00 * (1 - ty) + c10 * ty;
    const c1 = c01 * (1 - ty) + c11 * ty;
    return c0 * (1 - tz) + c1 * tz;
  }

  // Marching Tetrahedra (6-tetrahedra cube decomposition)
  const TETS = [
    [0, 5, 1, 6], [0, 1, 2, 6], [0, 2, 3, 6],
    [0, 3, 7, 6], [0, 7, 4, 6], [0, 4, 5, 6]
  ];
  const CORNER_OFF = [
    [0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0],
    [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]
  ];

  function buildIsosurface(iso) {
    const pos = [];
    const nrm = [];
    let tris = 0;
    const cx = new Float32Array(8);
    const cy = new Float32Array(8);
    const cz = new Float32Array(8);
    const cv = new Float32Array(8);

    function interp(a, b) {
      const va = cv[a], vb = cv[b];
      const d = vb - va;
      const t = Math.abs(d) > 1e-12 ? (iso - va) / d : 0.5;
      return [
        cx[a] + (cx[b] - cx[a]) * t,
        cy[a] + (cy[b] - cy[a]) * t,
        cz[a] + (cz[b] - cz[a]) * t
      ];
    }

    function pushTri(p0, p1, p2) {
      if (tris >= MAX_TRIS) return;
      const ux = p1[0] - p0[0], uy = p1[1] - p0[1], uz = p1[2] - p0[2];
      const vx = p2[0] - p0[0], vy = p2[1] - p0[1], vz = p2[2] - p0[2];
      let nx0 = uy * vz - uz * vy;
      let ny0 = uz * vx - ux * vz;
      let nz0 = ux * vy - uy * vx;
      const len = Math.hypot(nx0, ny0, nz0) || 1;
      nx0 /= len; ny0 /= len; nz0 /= len;
      pos.push(p0[0], p0[1], p0[2], p1[0], p1[1], p1[2], p2[0], p2[1], p2[2]);
      nrm.push(nx0, ny0, nz0, nx0, ny0, nz0, nx0, ny0, nz0);
      tris++;
    }

    for (let k = 0; k < nz - 1 && tris < MAX_TRIS; k++) {
      const z0 = normZ(k), z1 = normZ(k + 1);
      for (let j = 0; j < ny - 1 && tris < MAX_TRIS; j++) {
        const y0 = normY(j), y1 = normY(j + 1);
        for (let i = 0; i < nx - 1 && tris < MAX_TRIS; i++) {
          const x0 = normX(i), x1 = normX(i + 1);
          let hasLo = false, hasHi = false;
          for (let c = 0; c < 8; c++) {
            const [di, dj, dk] = CORNER_OFF[c];
            cx[c] = di ? x1 : x0;
            cy[c] = dj ? y1 : y0;
            cz[c] = dk ? z1 : z0;
            const v = field[((k + dk) * ny + (j + dj)) * nx + (i + di)];
            cv[c] = v;
            if (v < iso) hasLo = true; else hasHi = true;
          }
          if (!hasLo || !hasHi) continue;

          for (let t = 0; t < 6 && tris < MAX_TRIS; t++) {
            const tet = TETS[t];
            const inside = [], outside = [];
            for (let m = 0; m < 4; m++) {
              const idx = tet[m];
              if (cv[idx] >= iso) inside.push(idx); else outside.push(idx);
            }
            if (inside.length === 0 || inside.length === 4) continue;
            if (inside.length === 1) {
              const a = inside[0];
              pushTri(interp(a, outside[0]), interp(a, outside[1]), interp(a, outside[2]));
            } else if (inside.length === 3) {
              const a = outside[0];
              pushTri(interp(a, inside[0]), interp(a, inside[2]), interp(a, inside[1]));
            } else {
              const p00 = interp(inside[0], outside[0]);
              const p01 = interp(inside[0], outside[1]);
              const p10 = interp(inside[1], outside[0]);
              const p11 = interp(inside[1], outside[1]);
              pushTri(p00, p01, p11);
              pushTri(p00, p11, p10);
            }
          }
        }
      }
    }
    return {
      positions: new Float32Array(pos),
      normals: new Float32Array(nrm),
      count: tris * 3,
      capped: tris >= MAX_TRIS
    };
  }

  // Precompute capped volume sample cloud for translucent volume rendering
  const volPts = [];
  const totalVoxels = nx * ny * nz;
  const stride = Math.max(1, Math.ceil(Math.cbrt(totalVoxels / MAX_VOL_PTS)));
  for (let k = 0; k < nz; k += stride) {
    const pz = normZ(k);
    for (let j = 0; j < ny; j += stride) {
      const py = normY(j);
      for (let i = 0; i < nx; i += stride) {
        const val = field[(k * ny + j) * nx + i];
        const t = (val - vMin) / vSpan;
        const rgb = viridis(t);
        volPts.push({
          x: normX(i), y: py, z: pz, t,
          r: rgb[0] / 255, g: rgb[1] / 255, b: rgb[2] / 255
        });
      }
    }
  }

  // State
  const state = {
    yaw: 0.65,
    pitch: 0.48,
    zoom: 1.0,
    iso: vMin + vSpan * 0.55,
    opacity: 0.35,
    showIso: true,
    showVol: true,
    clipEnabled: false,
    clipAz: 35,
    clipEl: 25,
    clipOffset: 0.0,
    sliceIndex: Math.floor(nz / 2),
    mesh: null
  };
  state.mesh = buildIsosurface(state.iso);

  function clipNormal() {
    const az = (state.clipAz * PI) / 180;
    const el = (state.clipEl * PI) / 180;
    const ce = Math.cos(el);
    return [ce * Math.cos(az), ce * Math.sin(az), Math.sin(el)];
  }

  // Matrix math (column-major 4x4)
  function matMul(a, b) {
    const o = new Float32Array(16);
    for (let c = 0; c < 4; c++) {
      for (let r = 0; r < 4; r++) {
        o[c * 4 + r] =
          a[r] * b[c * 4] +
          a[4 + r] * b[c * 4 + 1] +
          a[8 + r] * b[c * 4 + 2] +
          a[12 + r] * b[c * 4 + 3];
      }
    }
    return o;
  }

  function makeMVP(aspect) {
    const cy = Math.cos(state.yaw), sy = Math.sin(state.yaw);
    const cp = Math.cos(state.pitch), sp = Math.sin(state.pitch);
    const rotY = new Float32Array([cy, 0, -sy, 0, 0, 1, 0, 0, sy, 0, cy, 0, 0, 0, 0, 1]);
    const rotX = new Float32Array([1, 0, 0, 0, 0, cp, sp, 0, 0, -sp, cp, 0, 0, 0, 0, 1]);
    const model = matMul(rotX, rotY);
    const dist = 4.2 / state.zoom;
    const view = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, -dist, 1]);
    const f = 1 / Math.tan(PI / 6);
    const near = 0.2, far = 20;
    const proj = new Float32Array([
      f / aspect, 0, 0, 0,
      0, f, 0, 0,
      0, 0, (far + near) / (near - far), -1,
      0, 0, (2 * far * near) / (near - far), 0
    ]);
    return { mvp: matMul(proj, matMul(view, model)), model };
  }

  function projectPoint(mvp, x, y, z, w, h) {
    const cx = mvp[0] * x + mvp[4] * y + mvp[8] * z + mvp[12];
    const cy = mvp[1] * x + mvp[5] * y + mvp[9] * z + mvp[13];
    const cz = mvp[2] * x + mvp[6] * y + mvp[10] * z + mvp[14];
    const cw = mvp[3] * x + mvp[7] * y + mvp[11] * z + mvp[15];
    if (cw <= 0.05) return null;
    return [(cx / cw * 0.5 + 0.5) * w, (0.5 - cy / cw * 0.5) * h, cz / cw];
  }

  // Build UI
  const summaryText =
    'Volume stack of ' + frames.length + ' slices (' + nx + 'x' + ny + 'x' + nz + ' active grid), ' +
    'range ' + fmt(vMin) + ' to ' + fmt(vMax) + ' ' + labels[2] +
    (downsampled ? ' (downsampled for interactive performance)' : '') + '.';
  section.append(element('p', summaryText, 'pv-summary'));

  const layout = element('div', '', 'pv-layout');
  const stageCol = element('div', '', 'pv-stage-col');
  const sideCol = element('div', '', 'pv-side-col');

  const canvasWrap = element('div', '', 'pv-canvas-wrap');
  const canvas3d = element('canvas', '', 'pv-canvas');
  canvas3d.width = 640;
  canvas3d.height = 460;
  canvas3d.setAttribute('role', 'img');
  canvas3d.setAttribute('aria-label', 'Interactive 3D volumetric render. Drag to orbit, wheel to zoom.');
  canvas3d.tabIndex = 0;

  const badge = element('div', '', 'pv-badge');
  const axisLegend = element('div', 'X: ' + labels[0] + ' | Y: ' + labels[1] + ' | Depth: slice index (0..' + (frames.length - 1) + ')', 'pv-axis-legend');
  canvasWrap.append(canvas3d, badge, axisLegend);
  stageCol.append(canvasWrap);

  // Colorbar
  const cbarWrap = element('div', '', 'pv-cbar-wrap');
  const cbar = element('canvas', '', 'pv-cbar');
  cbar.width = 256;
  cbar.height = 14;
  const cbarCtx = cbar.getContext('2d');
  if (cbarCtx) {
    for (let i = 0; i < 256; i++) {
      const [r, g, b] = viridis(i / 255);
      cbarCtx.fillStyle = 'rgb(' + r + ',' + g + ',' + b + ')';
      cbarCtx.fillRect(i, 0, 1, 14);
    }
  }
  const cbarLabels = element('div', '', 'pv-cbar-labels');
  cbarLabels.append(
    element('span', fmt(vMin) + ' ' + labels[2]),
    element('span', fmt((vMin + vMax) * 0.5)),
    element('span', fmt(vMax) + ' ' + labels[2])
  );
  cbarWrap.append(cbar, cbarLabels);
  stageCol.append(cbarWrap);

  // 2D Heatmap cross-section
  const sliceCard = element('div', '', 'pv-slice-card');
  const sliceHeading = element('h3', 'Cross-section heatmap', 'pv-subheading');
  const sliceCanvas = element('canvas', '', 'pv-slice-canvas');
  sliceCanvas.width = 260;
  sliceCanvas.height = 200;
  sliceCanvas.setAttribute('role', 'img');
  sliceCanvas.setAttribute('aria-label', '2D cross-section heatmap of the volume');
  const sliceCaption = element('div', '', 'pv-slice-caption');
  sliceCard.append(sliceHeading, sliceCanvas, sliceCaption);
  sideCol.append(sliceCard);

  // Controls
  const controls = element('div', '', 'pv-controls');
  function makeSlider(labelText, min, max, step, value, onInput) {
    const row = element('label', '', 'pv-ctrl');
    const head = element('span', '', 'pv-ctrl-head');
    const title = element('span', labelText);
    const out = element('output', String(value), 'pv-val');
    head.append(title, out);
    const input = element('input', '', 'pv-range');
    input.type = 'range';
    input.min = String(min);
    input.max = String(max);
    input.step = String(step);
    input.value = String(value);
    input.addEventListener('input', () => {
      const v = Number(input.value);
      out.textContent = onInput(v);
    });
    row.append(head, input);
    return { row, input, out };
  }

  function makeToggle(labelText, checked, onChange) {
    const row = element('label', '', 'pv-toggle');
    const input = element('input');
    input.type = 'checkbox';
    input.checked = checked;
    input.addEventListener('change', () => onChange(input.checked));
    row.append(input, element('span', labelText));
    return row;
  }

  const toggles = element('div', '', 'pv-toggles');
  toggles.append(
    makeToggle('Isosurface', state.showIso, v => { state.showIso = v; render(); }),
    makeToggle('Volume cloud', state.showVol, v => { state.showVol = v; render(); }),
    makeToggle('Oblique clip', state.clipEnabled, v => { state.clipEnabled = v; render(); renderSlice(); })
  );
  controls.append(toggles);

  let isoTimer = 0;
  const isoCtrl = makeSlider('Isosurface threshold (' + labels[2] + ')', vMin, vMax, vSpan / 100, state.iso, v => {
    state.iso = v;
    clearTimeout(isoTimer);
    isoTimer = setTimeout(() => {
      state.mesh = buildIsosurface(state.iso);
      uploadMesh();
      render();
    }, 30);
    return fmt(v);
  });
  isoCtrl.out.textContent = fmt(state.iso);

  const opCtrl = makeSlider('Volume opacity', 0.05, 0.9, 0.05, state.opacity, v => {
    state.opacity = v;
    render();
    return Math.round(v * 100) + '%';
  });
  opCtrl.out.textContent = Math.round(state.opacity * 100) + '%';

  const sliceCtrl = makeSlider('Depth slice index', 0, nz - 1, 1, state.sliceIndex, v => {
    state.sliceIndex = Math.round(v);
    renderSlice();
    return String(zCoords[state.sliceIndex]);
  });
  sliceCtrl.out.textContent = String(zCoords[state.sliceIndex]);

  const clipAzCtrl = makeSlider('Clip normal azimuth (deg)', -180, 180, 5, state.clipAz, v => {
    state.clipAz = v;
    render();
    if (state.clipEnabled) renderSlice();
    return v + ' deg';
  });
  clipAzCtrl.out.textContent = state.clipAz + ' deg';

  const clipElCtrl = makeSlider('Clip normal elevation (deg)', -90, 90, 5, state.clipEl, v => {
    state.clipEl = v;
    render();
    if (state.clipEnabled) renderSlice();
    return v + ' deg';
  });
  clipElCtrl.out.textContent = state.clipEl + ' deg';

  const clipOffCtrl = makeSlider('Clip plane offset', -1.2, 1.2, 0.05, state.clipOffset, v => {
    state.clipOffset = v;
    render();
    if (state.clipEnabled) renderSlice();
    return v.toFixed(2);
  });
  clipOffCtrl.out.textContent = state.clipOffset.toFixed(2);

  controls.append(isoCtrl.row, opCtrl.row, sliceCtrl.row, clipAzCtrl.row, clipElCtrl.row, clipOffCtrl.row);

  const toolbar = element('div', '', 'pv-toolbar');
  toolbar.append(
    action('Reset view', () => { state.yaw = 0.65; state.pitch = 0.48; state.zoom = 1.0; render(); }),
    action('Export CSV summary', () => {
      if (typeof save !== 'function') return;
      const rows = ['slice_index,figure,title,min,max'];
      frames.forEach((f, idx) => {
        let lo = Infinity, hi = -Infinity;
        for (const v of f.z) { if (v < lo) lo = v; if (v > hi) hi = v; }
        rows.push([idx, f.n, '"' + f.title.replace(/"/g, '""') + '"', lo, hi].join(','));
      });
      save('volume-summary.csv', 'text/csv', rows.join('\n'));
    })
  );
  controls.append(toolbar);
  sideCol.append(controls);

  layout.append(stageCol, sideCol);
  section.append(layout);

  // Static print view (hidden on screen, shown in print)
  const printBlock = element('div', '', 'pv-print-only');
  const printImg = element('img', '', 'pv-print-img');
  printImg.alt = 'Static volumetric render for print';
  const printSliceImg = element('img', '', 'pv-print-img');
  printSliceImg.alt = 'Static cross-section heatmap for print';
  const printMeta = element('p', summaryText + ' Threshold: ' + fmt(state.iso) + ' ' + labels[2] + '.', 'pv-print-meta');
  printBlock.append(printImg, printSliceImg, printMeta);
  section.append(printBlock);

  // WebGL renderer with Canvas2D painter fallback
  let gl = null;
  try {
    gl = canvas3d.getContext('webgl', { antialias: true, preserveDrawingBuffer: true });
  } catch { gl = null; }

  let progMesh = null, progPts = null, progLine = null;
  let bufPos = null, bufNrm = null, bufPts = null, bufAxes = null;
  const rendererName = gl ? 'WebGL' : 'Canvas2D';
  badge.textContent = rendererName;

  function compileShader(type, src) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) return null;
    return s;
  }

  function linkProgram(vsSrc, fsSrc) {
    const vs = compileShader(gl.VERTEX_SHADER, vsSrc);
    const fs = compileShader(gl.FRAGMENT_SHADER, fsSrc);
    if (!vs || !fs) return null;
    const p = gl.createProgram();
    gl.attachShader(p, vs);
    gl.attachShader(p, fs);
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) return null;
    return p;
  }

  if (gl) {
    progMesh = linkProgram(
      'attribute vec3 aPos; attribute vec3 aNrm; uniform mat4 uMVP; uniform mat4 uModel; varying vec3 vNrm; varying vec3 vPos;' +
      'void main(){ vPos = aPos; vNrm = normalize((uModel * vec4(aNrm, 0.0)).xyz); gl_Position = uMVP * vec4(aPos, 1.0); }',
      'precision mediump float; uniform vec3 uColor; uniform vec3 uClipN; uniform float uClipD; uniform float uClipOn; varying vec3 vNrm; varying vec3 vPos;' +
      'void main(){ if(uClipOn > 0.5 && dot(vPos, uClipN) > uClipD) discard; vec3 l = normalize(vec3(0.5, 0.7, 0.8));' +
      'float diff = abs(dot(normalize(vNrm), l)); vec3 col = uColor * (0.28 + 0.72 * diff); gl_FragColor = vec4(col, 0.94); }'
    );
    progPts = linkProgram(
      'attribute vec3 aPos; attribute vec4 aCol; uniform mat4 uMVP; uniform float uPtSize; varying vec4 vCol; varying vec3 vPos;' +
      'void main(){ vPos = aPos; vCol = aCol; gl_Position = uMVP * vec4(aPos, 1.0); gl_PointSize = uPtSize; }',
      'precision mediump float; uniform vec3 uClipN; uniform float uClipD; uniform float uClipOn; uniform float uAlpha; varying vec4 vCol; varying vec3 vPos;' +
      'void main(){ if(uClipOn > 0.5 && dot(vPos, uClipN) > uClipD) discard; vec2 c = gl_PointCoord - vec2(0.5); if(dot(c,c) > 0.25) discard;' +
      'gl_FragColor = vec4(vCol.rgb, vCol.a * uAlpha); }'
    );
    progLine = linkProgram(
      'attribute vec3 aPos; attribute vec3 aCol; uniform mat4 uMVP; varying vec3 vCol;' +
      'void main(){ vCol = aCol; gl_Position = uMVP * vec4(aPos, 1.0); }',
      'precision mediump float; varying vec3 vCol; void main(){ gl_FragColor = vec4(vCol, 1.0); }'
    );

    if (!progMesh || !progPts || !progLine) {
      gl = null;
      badge.textContent = 'Canvas2D';
    } else {
      bufPos = gl.createBuffer();
      bufNrm = gl.createBuffer();
      bufPts = gl.createBuffer();
      bufAxes = gl.createBuffer();

      const ptData = new Float32Array(volPts.length * 7);
      for (let i = 0; i < volPts.length; i++) {
        const p = volPts[i];
        const o = i * 7;
        ptData[o] = p.x; ptData[o + 1] = p.y; ptData[o + 2] = p.z;
        ptData[o + 3] = p.r; ptData[o + 4] = p.g; ptData[o + 5] = p.b;
        ptData[o + 6] = 0.15 + 0.85 * p.t;
      }
      gl.bindBuffer(gl.ARRAY_BUFFER, bufPts);
      gl.bufferData(gl.ARRAY_BUFFER, ptData, gl.STATIC_DRAW);

      const axesData = new Float32Array([
        -1, -1, -1, 0.08, 0.55, 0.58,  1, -1, -1, 0.08, 0.55, 0.58,
        -1, -1, -1, 0.12, 0.23, 0.37, -1,  1, -1, 0.12, 0.23, 0.37,
        -1, -1, -1, 0.39, 0.45, 0.55, -1, -1,  1, 0.39, 0.45, 0.55
      ]);
      gl.bindBuffer(gl.ARRAY_BUFFER, bufAxes);
      gl.bufferData(gl.ARRAY_BUFFER, axesData, gl.STATIC_DRAW);
    }
  }

  function uploadMesh() {
    if (!gl || !state.mesh) return;
    gl.bindBuffer(gl.ARRAY_BUFFER, bufPos);
    gl.bufferData(gl.ARRAY_BUFFER, state.mesh.positions, gl.STATIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, bufNrm);
    gl.bufferData(gl.ARRAY_BUFFER, state.mesh.normals, gl.STATIC_DRAW);
  }
  uploadMesh();

  function renderWebGL() {
    const w = canvas3d.width, h = canvas3d.height;
    gl.viewport(0, 0, w, h);
    gl.clearColor(0.97, 0.98, 0.99, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);

    const { mvp, model } = makeMVP(w / h);
    const cn = clipNormal();

    // Axes
    gl.useProgram(progLine);
    gl.uniformMatrix4fv(gl.getUniformLocation(progLine, 'uMVP'), false, mvp);
    gl.bindBuffer(gl.ARRAY_BUFFER, bufAxes);
    const lPos = gl.getAttribLocation(progLine, 'aPos');
    const lCol = gl.getAttribLocation(progLine, 'aCol');
    gl.enableVertexAttribArray(lPos);
    gl.enableVertexAttribArray(lCol);
    gl.vertexAttribPointer(lPos, 3, gl.FLOAT, false, 24, 0);
    gl.vertexAttribPointer(lCol, 3, gl.FLOAT, false, 24, 12);
    gl.drawArrays(gl.LINES, 0, 6);

    // Isosurface mesh
    if (state.showIso && state.mesh && state.mesh.count > 0) {
      gl.useProgram(progMesh);
      gl.uniformMatrix4fv(gl.getUniformLocation(progMesh, 'uMVP'), false, mvp);
      gl.uniformMatrix4fv(gl.getUniformLocation(progMesh, 'uModel'), false, model);
      const isoRgb = viridis((state.iso - vMin) / vSpan);
      gl.uniform3f(gl.getUniformLocation(progMesh, 'uColor'), isoRgb[0] / 255, isoRgb[1] / 255, isoRgb[2] / 255);
      gl.uniform3f(gl.getUniformLocation(progMesh, 'uClipN'), cn[0], cn[1], cn[2]);
      gl.uniform1f(gl.getUniformLocation(progMesh, 'uClipD'), state.clipOffset);
      gl.uniform1f(gl.getUniformLocation(progMesh, 'uClipOn'), state.clipEnabled ? 1.0 : 0.0);

      const mPos = gl.getAttribLocation(progMesh, 'aPos');
      const mNrm = gl.getAttribLocation(progMesh, 'aNrm');
      gl.bindBuffer(gl.ARRAY_BUFFER, bufPos);
      gl.enableVertexAttribArray(mPos);
      gl.vertexAttribPointer(mPos, 3, gl.FLOAT, false, 0, 0);
      gl.bindBuffer(gl.ARRAY_BUFFER, bufNrm);
      gl.enableVertexAttribArray(mNrm);
      gl.vertexAttribPointer(mNrm, 3, gl.FLOAT, false, 0, 0);
      gl.drawArrays(gl.TRIANGLES, 0, state.mesh.count);
    }

    // Translucent volume samples
    if (state.showVol && volPts.length > 0) {
      gl.depthMask(false);
      gl.useProgram(progPts);
      gl.uniformMatrix4fv(gl.getUniformLocation(progPts, 'uMVP'), false, mvp);
      gl.uniform1f(gl.getUniformLocation(progPts, 'uPtSize'), Math.max(3, 6 * state.zoom));
      gl.uniform3f(gl.getUniformLocation(progPts, 'uClipN'), cn[0], cn[1], cn[2]);
      gl.uniform1f(gl.getUniformLocation(progPts, 'uClipD'), state.clipOffset);
      gl.uniform1f(gl.getUniformLocation(progPts, 'uClipOn'), state.clipEnabled ? 1.0 : 0.0);
      gl.uniform1f(gl.getUniformLocation(progPts, 'uAlpha'), state.opacity * 0.45);

      gl.bindBuffer(gl.ARRAY_BUFFER, bufPts);
      const pPos = gl.getAttribLocation(progPts, 'aPos');
      const pCol = gl.getAttribLocation(progPts, 'aCol');
      gl.enableVertexAttribArray(pPos);
      gl.enableVertexAttribArray(pCol);
      gl.vertexAttribPointer(pPos, 3, gl.FLOAT, false, 28, 0);
      gl.vertexAttribPointer(pCol, 4, gl.FLOAT, false, 28, 12);
      gl.drawArrays(gl.POINTS, 0, volPts.length);
      gl.depthMask(true);
    }
  }

  function renderCanvas2D() {
    const ctx = canvas3d.getContext('2d');
    if (!ctx) return;
    const w = canvas3d.width, h = canvas3d.height;
    ctx.fillStyle = '#f8fafc';
    ctx.fillRect(0, 0, w, h);

    const { mvp } = makeMVP(w / h);
    const cn = clipNormal();

    // Axes
    const origin = projectPoint(mvp, -1, -1, -1, w, h);
    const axEnds = [
      [1, -1, -1, '#0d7377'],
      [-1, 1, -1, '#1e3a5f'],
      [-1, -1, 1, '#64748b']
    ];
    if (origin) {
      ctx.lineWidth = 1.5;
      for (const [x, y, z, col] of axEnds) {
        const p = projectPoint(mvp, x, y, z, w, h);
        if (!p) continue;
        ctx.strokeStyle = col;
        ctx.beginPath();
        ctx.moveTo(origin[0], origin[1]);
        ctx.lineTo(p[0], p[1]);
        ctx.stroke();
      }
    }

    // Painter's algorithm for isosurface triangles (capped for 2D)
    if (state.showIso && state.mesh && state.mesh.count > 0) {
      const pos = state.mesh.positions;
      const nrm = state.mesh.normals;
      const tris = [];
      const max2d = Math.min(state.mesh.count / 3, 6000);
      const step = Math.max(1, Math.floor((state.mesh.count / 3) / max2d));
      const isoRgb = viridis((state.iso - vMin) / vSpan);

      for (let t = 0; t < state.mesh.count / 3; t += step) {
        const b = t * 9;
        const mx = (pos[b] + pos[b + 3] + pos[b + 6]) / 3;
        const my = (pos[b + 1] + pos[b + 4] + pos[b + 7]) / 3;
        const mz = (pos[b + 2] + pos[b + 5] + pos[b + 8]) / 3;
        if (state.clipEnabled && (mx * cn[0] + my * cn[1] + mz * cn[2]) > state.clipOffset) continue;
        const p0 = projectPoint(mvp, pos[b], pos[b + 1], pos[b + 2], w, h);
        const p1 = projectPoint(mvp, pos[b + 3], pos[b + 4], pos[b + 5], w, h);
        const p2 = projectPoint(mvp, pos[b + 6], pos[b + 7], pos[b + 8], w, h);
        if (!p0 || !p1 || !p2) continue;
        const shade = 0.3 + 0.7 * Math.abs(nrm[b] * 0.45 + nrm[b + 1] * 0.65 + nrm[b + 2] * 0.6);
        tris.push({ p0, p1, p2, z: (p0[2] + p1[2] + p2[2]) / 3, shade });
      }
      tris.sort((a, b) => b.z - a.z);
      for (const tr of tris) {
        ctx.fillStyle = 'rgb(' + Math.round(isoRgb[0] * tr.shade) + ',' + Math.round(isoRgb[1] * tr.shade) + ',' + Math.round(isoRgb[2] * tr.shade) + ')';
        ctx.beginPath();
        ctx.moveTo(tr.p0[0], tr.p0[1]);
        ctx.lineTo(tr.p1[0], tr.p1[1]);
        ctx.lineTo(tr.p2[0], tr.p2[1]);
        ctx.closePath();
        ctx.fill();
      }
    }

    // Translucent volume samples
    if (state.showVol) {
      const step = Math.max(1, Math.floor(volPts.length / 4000));
      for (let i = 0; i < volPts.length; i += step) {
        const p = volPts[i];
        if (state.clipEnabled && (p.x * cn[0] + p.y * cn[1] + p.z * cn[2]) > state.clipOffset) continue;
        const pr = projectPoint(mvp, p.x, p.y, p.z, w, h);
        if (!pr) continue;
        ctx.fillStyle = 'rgba(' + Math.round(p.r * 255) + ',' + Math.round(p.g * 255) + ',' + Math.round(p.b * 255) + ',' + (state.opacity * 0.35 * (0.2 + 0.8 * p.t)).toFixed(3) + ')';
        ctx.fillRect(pr[0] - 2, pr[1] - 2, 4, 4);
      }
    }
  }

  function renderSlice() {
    const ctx = sliceCanvas.getContext('2d');
    if (!ctx) return;
    const w = sliceCanvas.width, h = sliceCanvas.height;
    const img = ctx.createImageData(w, h);
    const data = img.data;

    if (state.clipEnabled) {
      const n = clipNormal();
      const ref = Math.abs(n[2]) < 0.9 ? [0, 0, 1] : [1, 0, 0];
      let ux = ref[1] * n[2] - ref[2] * n[1];
      let uy = ref[2] * n[0] - ref[0] * n[2];
      let uz = ref[0] * n[1] - ref[1] * n[0];
      const ul = Math.hypot(ux, uy, uz) || 1;
      ux /= ul; uy /= ul; uz /= ul;
      const vx = n[1] * uz - n[2] * uy;
      const vy = n[2] * ux - n[0] * uz;
      const vz = n[0] * uy - n[1] * ux;

      for (let py = 0; py < h; py++) {
        const s = (1 - (py / (h - 1)) * 2) * 1.2;
        for (let px = 0; px < w; px++) {
          const r = ((px / (w - 1)) * 2 - 1) * 1.2;
          const x = n[0] * state.clipOffset + ux * r + vx * s;
          const y = n[1] * state.clipOffset + uy * r + vy * s;
          const z = n[2] * state.clipOffset + uz * r + vz * s;
          const idx = (py * w + px) * 4;
          if (Math.abs(x) <= 1 && Math.abs(y) <= 1 && Math.abs(z) <= 1) {
            const val = sampleField(x, y, z);
            const [cr, cg, cb] = viridis((val - vMin) / vSpan);
            data[idx] = cr; data[idx + 1] = cg; data[idx + 2] = cb; data[idx + 3] = 255;
          } else {
            data[idx] = 241; data[idx + 1] = 245; data[idx + 2] = 249; data[idx + 3] = 255;
          }
        }
      }
      sliceCaption.textContent = 'Oblique plane (az ' + state.clipAz + ' deg, el ' + state.clipEl + ' deg, d ' + state.clipOffset.toFixed(2) + ')';
    } else {
      const k = state.sliceIndex;
      for (let py = 0; py < h; py++) {
        const fy = (1 - py / (h - 1)) * (ny - 1);
        const j = Math.round(fy);
        for (let px = 0; px < w; px++) {
          const i = Math.round((px / (w - 1)) * (nx - 1));
          const val = field[(k * ny + j) * nx + i];
          const [cr, cg, cb] = viridis((val - vMin) / vSpan);
          const idx = (py * w + px) * 4;
          data[idx] = cr; data[idx + 1] = cg; data[idx + 2] = cb; data[idx + 3] = 255;
        }
      }
      const f = frames[ik[k]];
      sliceCaption.textContent = 'Depth slice ' + zCoords[k] + ': ' + (f ? f.title : '');
    }
    ctx.putImageData(img, 0, 0);
  }

  function updatePrintSnapshots() {
    try {
      printImg.src = canvas3d.toDataURL('image/png');
      printSliceImg.src = sliceCanvas.toDataURL('image/png');
    } catch { /* ignore tainted canvas */ }
  }

  function render() {
    if (gl) renderWebGL(); else renderCanvas2D();
  }

  // Orbit & zoom pointer/keyboard controls
  let dragging = false, lastX = 0, lastY = 0;
  canvas3d.addEventListener('pointerdown', e => {
    dragging = true;
    lastX = e.clientX;
    lastY = e.clientY;
    canvas3d.setPointerCapture(e.pointerId);
  });
  canvas3d.addEventListener('pointermove', e => {
    if (!dragging) return;
    state.yaw += (e.clientX - lastX) * 0.01;
    state.pitch = Math.max(-1.45, Math.min(1.45, state.pitch + (e.clientY - lastY) * 0.01));
    lastX = e.clientX;
    lastY = e.clientY;
    render();
  });
  canvas3d.addEventListener('pointerup', () => { dragging = false; });
  canvas3d.addEventListener('pointercancel', () => { dragging = false; });
  canvas3d.addEventListener('wheel', e => {
    e.preventDefault();
    state.zoom = Math.max(0.5, Math.min(2.5, state.zoom * (e.deltaY > 0 ? 0.92 : 1.08)));
    render();
  }, { passive: false });
  canvas3d.addEventListener('keydown', e => {
    if (e.key === 'ArrowLeft') { state.yaw -= 0.1; render(); }
    else if (e.key === 'ArrowRight') { state.yaw += 0.1; render(); }
    else if (e.key === 'ArrowUp') { state.pitch = Math.min(1.45, state.pitch + 0.1); render(); }
    else if (e.key === 'ArrowDown') { state.pitch = Math.max(-1.45, state.pitch - 0.1); render(); }
  });

  render();
  renderSlice();
  updatePrintSnapshots();
  window.addEventListener('beforeprint', updatePrintSnapshots);
})();
