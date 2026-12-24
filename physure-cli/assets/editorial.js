(() => {
  'use strict';

  const CAPS = {
    sourceChars: 200000,
    sourceLines: 4000,
    bibEntries: 200,
    conclusions: 50,
    diagnostics: 500,
    rowsPerResult: 100,
    proseNodes: 1500
  };

  const DATA = (typeof run !== 'undefined' && run && typeof run === 'object') ? run : {};
  const RESULTS = Array.isArray(DATA.results) ? DATA.results : [];
  const INPUTS = Array.isArray(DATA.inputs) ? DATA.inputs : [];
  const REFERENCES = Array.isArray(DATA.references) ? DATA.references : [];
  const DIAGNOSTICS = Array.isArray(DATA.diagnostics) ? DATA.diagnostics : [];
  const WARNINGS = Array.isArray(DATA.warnings) ? DATA.warnings : [];

  const el = (tag, text, cls) => {
    if (typeof element === 'function') return element(tag, text, cls);
    const n = document.createElement(tag);
    if (text != null) n.textContent = String(text);
    if (cls) n.className = cls;
    return n;
  };

  const mkPanel = (title, open) => {
    if (typeof panel === 'function') return panel(title, !!open);
    const d = document.createElement('details');
    d.className = 'analysis';
    if (open) d.open = true;
    const s = document.createElement('summary');
    s.textContent = String(title || '');
    d.appendChild(s);
    return d;
  };

  const mkAction = (label, cb) => {
    if (typeof action === 'function') return action(label, cb);
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = String(label || '');
    b.addEventListener('click', cb);
    return b;
  };

  const fmtNum = (n) => {
    if (typeof n !== 'number' || !Number.isFinite(n)) return '—';
    if (typeof digits === 'function') {
      const s = digits(n);
      return (typeof s === 'string' && s && !/NaN|Infinity/i.test(s)) ? s : '—';
    }
    return Number(n.toPrecision(6)).toString();
  };

  const fmtQty = (val, u, unit) => {
    const v = fmtNum(val);
    if (v === '—') return '—';
    const hasU = typeof u === 'number' && Number.isFinite(u) && u > 0;
    const uStr = hasU ? ` ± ${fmtNum(u)}` : '';
    const unitStr = (typeof unit === 'string' && unit.trim()) ? ` ${unit.trim()}` : '';
    return `${v}${uStr}${unitStr}`;
  };

  const safeId = (s) => String(s || '').replace(/[^a-zA-Z0-9_-]/g, '_').slice(0, 64);

  const safeHex = (s) => {
    if (typeof s !== 'string') return null;
    const t = s.trim();
    return /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(t) ? t : null;
  };

  const readSource = () => {
    try {
      const a = document.querySelector('#source a[download]');
      if (!a || typeof a.href !== 'string') return '';
      const idx = a.href.indexOf(',');
      if (idx < 0) return '';
      const raw = a.href.slice(idx + 1);
      const decoded = typeof decode64 === 'function' ? decode64(raw) : atob(raw);
      return typeof decoded === 'string' ? decoded.slice(0, CAPS.sourceChars) : '';
    } catch (_) {
      return '';
    }
  };

  const parseDirectives = (src) => {
    const meta = {
      profile: 'technical',
      brand: '',
      accent: null,
      bib: new Map(),
      conclusions: []
    };
    const lines = src.split(/\r?\n/, CAPS.sourceLines);
    for (let i = 0; i < lines.length; i++) {
      const m = /^\s*#\s*@([a-zA-Z0-9_-]+)\s*:\s*(.*)$/.exec(lines[i]);
      if (!m) continue;
      const key = m[1].toLowerCase();
      const val = m[2].trim();
      if (!val) continue;
      if (key === 'profile') {
        const p = val.toLowerCase();
        if (p === 'journal' || p === 'technical' || p === 'textbook') meta.profile = p;
      } else if (key === 'brand') {
        meta.brand = val.slice(0, 120);
      } else if (key === 'accent') {
        const h = safeHex(val);
        if (h) meta.accent = h;
      } else if (key === 'bib' && meta.bib.size < CAPS.bibEntries) {
        const sep = val.indexOf('|');
        if (sep > 0) {
          const bKey = val.slice(0, sep).trim().slice(0, 64);
          const cite = val.slice(sep + 1).trim().slice(0, 500);
          if (bKey && cite && !meta.bib.has(bKey)) meta.bib.set(bKey, cite);
        }
      } else if (key === 'conclusion' && meta.conclusions.length < CAPS.conclusions) {
        meta.conclusions.push(val.slice(0, 80));
      }
    }
    return meta;
  };

  const applyProfileAndBrand = (meta) => {
    const root = document.documentElement;
    const profiles = ['journal', 'technical', 'textbook'];
    const setProfile = (p) => {
      profiles.forEach((k) => root.classList.remove(`pub-profile-${k}`));
      root.classList.add(`pub-profile-${p}`);
    };
    if (run && run.publicationProfile) meta.profile = run.publicationProfile;
    setProfile(meta.profile);
    if (meta.accent) root.style.setProperty('--pub-accent', meta.accent);

    const overview = document.getElementById('overview') || document.body;
    if (meta.brand) {
      const header = el('div', null, 'pub-brand-bar');
      header.appendChild(el('span', meta.brand, 'pub-brand-name'));
      header.appendChild(el('span', `Profile: ${meta.profile}`, 'pub-profile-badge'));
      overview.insertBefore(header, overview.firstChild);
    }

    const ctrl = el('div', null, 'pub-controls');
    ctrl.setAttribute('role', 'group');
    ctrl.setAttribute('aria-label', 'Publication profile');
    ctrl.appendChild(el('span', 'Profile:', 'pub-ctrl-label'));
    profiles.forEach((p) => {
      const btn = mkAction(p, () => {
        setProfile(p);
        ctrl.querySelectorAll('button').forEach((b) => {
          b.setAttribute('aria-pressed', b.textContent === p ? 'true' : 'false');
        });
      });
      btn.className = 'pub-btn';
      btn.setAttribute('aria-pressed', p === meta.profile ? 'true' : 'false');
      ctrl.appendChild(btn);
    });
    overview.insertBefore(ctrl, overview.firstChild);
  };

  const buildSymbolIndex = () => {
    const map = new Map();
    INPUTS.forEach((inp) => {
      if (inp && typeof inp.name === 'string' && inp.name) {
        map.set(inp.name, { kind: 'input', item: inp, href: inp.line ? `#result-${inp.line}` : '#overview' });
      }
    });
    RESULTS.forEach((r) => {
      if (r && typeof r.name === 'string' && r.name) {
        map.set(r.name, { kind: 'result', item: r, href: r.line ? `#result-${r.line}` : '#calculations' });
      }
    });
    return map;
  };

  const renderConclusions = (meta, symMap) => {
    if (!meta.conclusions.length) return;
    const host = document.getElementById('overview') || document.getElementById('review');
    if (!host) return;
    const sec = el('section', null, 'pub-conclusions');
    sec.setAttribute('aria-label', 'Key conclusions');
    sec.appendChild(el('h3', 'Conclusions', 'pub-section-title'));
    const list = el('ul', null, 'pub-conclusion-list');
    const byLine = new Map();
    RESULTS.forEach((r) => { if (r && r.line != null) byLine.set(r.line, r); });
    INPUTS.forEach((inp) => { if (inp && inp.line != null && !byLine.has(inp.line)) byLine.set(inp.line, inp); });

    meta.conclusions.forEach((name) => {
      const entry = symMap.get(name);
      const li = el('li', null, 'pub-conclusion-item');
      if (!entry) {
        li.textContent = `${name}: not found in calculation results.`;
        list.appendChild(li);
        return;
      }
      const r = entry.item;
      const a = el('a', r.name, 'pub-sym-link');
      a.href = entry.href;
      li.appendChild(a);
      li.appendChild(document.createTextNode(` evaluates to ${fmtQty(r.value, r.u, r.unit)}`));
      if (Array.isArray(r.parents) && r.parents.length) {
        const validParents = r.parents.map((ln) => byLine.get(ln)).filter(Boolean).slice(0, 8);
        if (validParents.length) {
          li.appendChild(document.createTextNode(' from '));
          validParents.forEach((p, idx) => {
            if (idx > 0) li.appendChild(document.createTextNode(', '));
            const pa = el('a', p.name || `line ${p.line}`, 'pub-sym-link');
            pa.href = p.line ? `#result-${p.line}` : '#calculations';
            li.appendChild(pa);
          });
        }
      }
      li.appendChild(document.createTextNode('.'));
      list.appendChild(li);
    });
    sec.appendChild(list);
    host.appendChild(sec);
  };

  const processCitations = (meta) => {
    const citedOrder = [];
    const citedIndex = new Map();
    const getNum = (key) => {
      if (!citedIndex.has(key)) {
        citedOrder.push(key);
        citedIndex.set(key, citedOrder.length);
      }
      return citedIndex.get(key);
    };

    const proseEls = document.querySelectorAll('.latex-prose');
    let visited = 0;
    proseEls.forEach((root) => {
      if (visited >= CAPS.proseNodes) return;
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
        acceptNode(node) {
          if (!node.nodeValue || node.nodeValue.indexOf('[cite:') < 0) return NodeFilter.FILTER_REJECT;
          let p = node.parentElement;
          while (p && p !== root) {
            if (p.classList && (p.classList.contains('katex') || p.classList.contains('katex-display') || p.classList.contains('katex-mathml'))) {
              return NodeFilter.FILTER_REJECT;
            }
            const t = p.tagName;
            if (t === 'CODE' || t === 'PRE' || t === 'SCRIPT' || t === 'STYLE' || t === 'A') {
              return NodeFilter.FILTER_REJECT;
            }
            p = p.parentElement;
          }
          return NodeFilter.FILTER_ACCEPT;
        }
      });
      const nodes = [];
      let cur;
      while ((cur = walker.nextNode()) && visited < CAPS.proseNodes) {
        nodes.push(cur);
        visited++;
      }
      nodes.forEach((txt) => {
        const val = txt.nodeValue;
        const frag = document.createDocumentFragment();
        const re = /\[cite:([a-zA-Z0-9_.:-]+)\]/g;
        let last = 0;
        let m;
        while ((m = re.exec(val)) !== null) {
          if (m.index > last) frag.appendChild(document.createTextNode(val.slice(last, m.index)));
          const key = m[1];
          const num = getNum(key);
          const sup = el('sup', null, 'pub-cite-ref');
          const a = el('a', `[${num}]`, 'pub-cite-link');
          a.href = `#bib-${safeId(key)}`;
          a.title = meta.bib.get(key) || `Unresolved citation: ${key}`;
          sup.appendChild(a);
          frag.appendChild(sup);
          last = re.lastIndex;
        }
        if (last < val.length) frag.appendChild(document.createTextNode(val.slice(last)));
        if (txt.parentNode) txt.parentNode.replaceChild(frag, txt);
      });
    });

    meta.bib.forEach((_, k) => { if (!citedIndex.has(k)) getNum(k); });
    if (!citedOrder.length) return;

    const host = document.getElementById('evidence') || document.getElementById('review') || document.body;
    const sec = el('section', null, 'pub-bibliography');
    sec.id = 'bibliography';
    sec.appendChild(el('h2', 'Bibliography', 'pub-section-title'));
    const ol = el('ol', null, 'pub-bib-list');
    citedOrder.forEach((key) => {
      const li = el('li', null, 'pub-bib-item');
      li.id = `bib-${safeId(key)}`;
      li.appendChild(el('span', `[${key}] `, 'pub-bib-key'));
      li.appendChild(document.createTextNode(meta.bib.get(key) || 'Citation entry not defined in source.'));
      ol.appendChild(li);
    });
    sec.appendChild(ol);
    host.appendChild(sec);
  };

  const buildTable = (headers, rows, cls) => {
    const wrap = el('div', null, 'pub-table-wrap');
    const tbl = el('table', null, cls);
    const thead = el('thead');
    const trh = el('tr');
    headers.forEach((h) => trh.appendChild(el('th', h)));
    thead.appendChild(trh);
    tbl.appendChild(thead);
    const tbody = el('tbody');
    rows.forEach((cells) => {
      const tr = el('tr');
      cells.forEach((c) => {
        const td = el('td');
        if (c instanceof Node) td.appendChild(c);
        else td.textContent = c == null ? '—' : String(c);
        tr.appendChild(td);
      });
      tbody.appendChild(tr);
    });
    tbl.appendChild(tbody);
    wrap.appendChild(tbl);
    return wrap;
  };

  const enhanceResults = (symMap) => {
    RESULTS.forEach((r) => {
      if (!r || r.line == null) return;
      const box = document.getElementById(`result-${r.line}`);
      if (!box) return;

      const dev = Array.isArray(r.development) ? r.development.slice(0, CAPS.rowsPerResult) : [];
      const parts = Array.isArray(r.partials) ? r.partials.slice(0, CAPS.rowsPerResult) : [];
      const prop = (typeof r.propagation === 'string' && r.propagation.trim()) ? r.propagation.trim() : '';

      const totalRows = dev.length + parts.length + (Array.isArray(r.trace) ? r.trace.length : 0);
      if (totalRows > 6) box.classList.add('pub-long-calc');

      if (!dev.length && !parts.length && !prop) return;

      let details = box.querySelector('details.analysis');
      if (!details) {
        details = mkPanel('Analysis details', false);
        box.appendChild(details);
      }

      if (dev.length) {
        const blk = el('div', null, 'pub-subblock');
        blk.appendChild(el('h4', 'Development', 'pub-subtitle'));
        const rows = dev.map((d) => [
          d && d.formula ? String(d.formula) : '—',
          fmtQty(d && d.value, null, d && d.unit)
        ]);
        blk.appendChild(buildTable(['Formula', 'Value'], rows, 'pub-table pub-development'));
        details.appendChild(blk);
      }

      if (parts.length) {
        const blk = el('div', null, 'pub-subblock');
        blk.appendChild(el('h4', 'Partial derivatives', 'pub-subtitle'));
        const rows = parts.map((p) => {
          const inpName = p && p.input ? String(p.input) : '—';
          let inpCell = inpName;
          const ref = symMap.get(inpName);
          if (ref) {
            const a = el('a', inpName, 'pub-sym-link');
            a.href = ref.href;
            inpCell = a;
          }
          return [
            inpCell,
            p && p.formula ? String(p.formula) : '—',
            fmtQty(p && p.value, null, p && p.unit)
          ];
        });
        blk.appendChild(buildTable(['Input', 'Derivative', 'Sensitivity'], rows, 'pub-table partials'));
        details.appendChild(blk);
      }

      if (prop) {
        const blk = el('div', null, 'pub-subblock pub-propagation');
        blk.appendChild(el('h4', 'Uncertainty propagation (model expression; independence not assumed)', 'pub-subtitle'));
        blk.appendChild(el('code', prop, 'pub-code'));
        details.appendChild(blk);
      }
    });
  };

  const renderDiagnosticsAndCertificate = (src, meta) => {
    const host = document.getElementById('evidence') || document.getElementById('review') || document.body;
    const items = DIAGNOSTICS.slice(0, CAPS.diagnostics);
    const counts = { verified: 0, failed: 0, inconclusive: 0, untested: 0 };
    items.forEach((d) => {
      const st = d && typeof d.status === 'string' ? d.status.toLowerCase() : 'untested';
      if (Object.prototype.hasOwnProperty.call(counts, st)) counts[st]++;
      else counts.untested++;
    });

    const diagSec = el('section', null, 'pub-diagnostics');
    diagSec.id = 'diagnostics';
    diagSec.appendChild(el('h2', 'Diagnostics', 'pub-section-title'));

    const summary = el('div', null, 'pub-diag-summary');
    Object.keys(counts).forEach((k) => {
      summary.appendChild(el('span', `${k}: ${counts[k]}`, `pub-badge pub-status-${k}`));
    });
    diagSec.appendChild(summary);

    if (items.length) {
      const rows = items.map((d) => {
        const st = d && typeof d.status === 'string' ? d.status.toLowerCase() : 'untested';
        const badge = el('span', st, `pub-badge pub-status-${st}`);
        let lineCell = '—';
        if (d && d.line != null && Number.isFinite(Number(d.line))) {
          const a = el('a', `L${d.line}`, 'pub-sym-link');
          a.href = `#result-${d.line}`;
          lineCell = a;
        }
        return [
          d && d.name ? String(d.name) : '—',
          badge,
          d && d.message ? String(d.message) : '—',
          d && d.action ? String(d.action) : '—',
          lineCell
        ];
      });
      const det = mkPanel(`Diagnostic checks (${items.length})`, counts.failed > 0);
      det.appendChild(buildTable(['Check', 'Status', 'Message', 'Action', 'Line'], rows, 'pub-table pub-diag-table'));
      diagSec.appendChild(det);
    } else {
      diagSec.appendChild(el('p', 'No diagnostic records reported in this run.', 'pub-muted'));
    }
    host.appendChild(diagSec);

    const certSec = el('section', null, 'pub-certificate');
    certSec.id = 'certificate';
    certSec.appendChild(el('h2', 'Validation Certificate (Unsigned)', 'pub-section-title'));
    certSec.appendChild(el('p', 'Local self-reported JSON record of engine metadata, source hash, reference checks, and diagnostics. Not cryptographically signed.', 'pub-muted'));

    const buildCert = () => ({
      schema: 'physure-validation-certificate/v1',
      signed: false,
      signature: null,
      notice: 'UNSIGNED — local self-reported validation record, not cryptographically signed.',
      generatedAt: new Date().toISOString(),
      publication: { profile: meta.profile, brand: meta.brand || null },
      engine: { version: DATA.version || null, settings: DATA.settings || null },
      hash: { algorithm: 'sha256', value: DATA.sha256 || null },
      source: { characters: src.length, lines: src ? src.split(/\r?\n/).length : 0, text: src },
      references: REFERENCES.map((r) => ({ name: r && r.name ? String(r.name) : null, passed: !!(r && r.passed) })),
      warnings: WARNINGS.map((w) => String(w)),
      diagnostics: { summary: counts, items },
      crucible: DATA.crucible != null ? DATA.crucible : null
    });

    const dlBtn = mkAction('Download Unsigned Certificate (JSON)', () => {
      const json = JSON.stringify(buildCert(), null, 2);
      if (typeof save === 'function') save('validation-certificate.json', 'application/json', json);
    });
    dlBtn.className = 'pub-btn pub-btn-primary';
    certSec.appendChild(dlBtn);
    host.appendChild(certSec);
  };

  const src = readSource();
  const meta = parseDirectives(src);
  const symMap = buildSymbolIndex();

  applyProfileAndBrand(meta);
  renderConclusions(meta, symMap);
  processCitations(meta);
  enhanceResults(symMap);
  renderDiagnosticsAndCertificate(src, meta);
})();
