// Publication controls use the immutable native record. Live experiments have their own state.
(() => {
    const root = document.querySelector('main');
    const nav = document.querySelector('nav');
    const overview = document.querySelector('#overview');
    const lang = document.documentElement.lang;
    const strings = {
        en: ['Contents','Present','Night','Saved results','Inputs','Results','Figures','Run record','Search by name, line or unit','Reference checks','Assumptions','Sources','Relative standard uncertainty','Close','No matches'],
        es: ['Índice','Presentar','Noche','Resultados guardados','Entradas','Resultados','Figuras','Registro','Buscar por nombre, línea o unidad','Comprobaciones de referencia','Supuestos','Referencias','Incertidumbre estándar relativa','Cerrar','Sin coincidencias'],
        de: ['Inhalt','Vorführen','Nacht','Gespeicherte Ergebnisse','Eingaben','Ergebnisse','Abbildungen','Protokoll','Name, Zeile oder Einheit suchen','Referenzprüfungen','Annahmen','Quellen','Relative Standardunsicherheit','Schließen','Keine Treffer'],
        fr: ['Sommaire','Présenter','Nuit','Résultats enregistrés','Entrées','Résultats','Figures','Exécution','Chercher par nom, ligne ou unité','Vérifications de référence','Hypothèses','Références','Incertitude type relative','Fermer','Aucun résultat']
    }[lang];
    const [contents,present,night,saved,inputs,results,charts,record,search,checks,assumptions,sources,relative,close,empty]=strings;
    const source = decode64(document.querySelector('#source a[download]').href.split(',')[1]);
    const tags = key => source.split(/\r?\n/).map(s=>s.trim()).filter(s=>s.startsWith('# @'+key+':'))
        .map(s=>s.slice(s.indexOf(':')+1).trim()).filter(Boolean);
    const byLine = new Set(run.inputs.map(i=>i.line));
    const outputs = run.results.filter(r=>!byLine.has(r.line));
    const link = (title,id) => {
        const a=element('a',title);
        a.href='#'+id;
        return a;
    };
    const named = tags('highlight').flatMap(line=>line.split(/\s+/));
    const chosen = named.length ? named.map(name=>outputs.findLast(r=>r.name===name)).filter(Boolean) : outputs.slice(-3);
    const cards=element('div',undefined,'highlights');
    for(const r of chosen) {
        const card=link('', 'result-'+r.line);
        card.append(element('span',r.name.replaceAll('_',' ')),element('strong',r.text));
        card.append(element('small',r.u>0 && r.value ? relative+'  '+digits(Math.abs(100*r.u/r.value))+'%' : 'L'+r.line+' · '+(r.dimension||r.unit||'1')));
        cards.append(card);
    }
    const index=panel([inputs+' '+run.inputs.length,results+' '+outputs.length,charts+' '+figures.length].join('   ·   '));
    index.id='nomenclature';
    const groups=[[inputs,run.results.filter(r=>byLine.has(r.line))],[results,outputs]];
    for(const [title,items] of groups) {
        if(!items.length)continue;
        index.append(element('b',title));
        for(const r of items) {
            const row=link('', 'result-'+r.line);
            row.className='entry';
            row.append(element('span','L'+r.line+'  '+r.name),element('span',r.text),element('small',r.dimension));
            index.append(row);
        }
    }
    if(run.results.length) {
        if(chosen.length)overview.append(element('div',saved,'eyebrow'),cards);
        overview.append(index);
    }
    function notes(title,items,where) {
        if(!items.length)return;
        const box=element('div',undefined,'report-notes');
        box.append(element('b',title));
        for(const text of items)box.append(element('p',text));
        where.append(box);
    }
    notes(assumptions,tags('assumption'),overview);
    notes(sources,tags('cite'),document.querySelector('#evidence'));
    if(run.references.length) {
        const failed=run.references.filter(c=>!c.passed).length;
        const d=panel(checks+'  ·  '+(run.references.length-failed)+' / '+run.references.length,!!failed || document.body.matches('.engineering,.laboratory'));
        d.id='references';
        if(failed)d.classList.add('failed');
        for(const c of run.references) {
            const result=run.results.find(r=>r.name===c.name);
            const row=element('div',undefined,'check-row');
            row.append(element('b',c.passed?'PASS':'FAIL'),result?link(c.name,'result-'+result.line):element('span',c.name),
                element('span',c.passed ? digits(c.actual)+' '+c.unit+'  ·  |Δ| = '+digits(Math.abs(c.expected-c.actual))+' ≤ '+digits(c.tolerance) : c.message));
            d.append(row);
            if(c.expected!=null)d.append(element('small','Reference '+c.expected+' ± '+c.tolerance+' '+c.unit+'   ·   observed '+(c.actual??'—')+' '+(result?.unit??'')));
        }
        overview.append(d);
    }
    if(run.crucible) {
        const c=run.crucible;
        const d=panel('Crucible · '+(c.error?'No matching evidence':c.passed+' / '+c.matched+' engine cases passed'),true);
        d.append(element('p',c.error || 'Imported engine checks apply to this executable. The equations in this report require separate reference checks.'));
        if(!c.error)d.append(facts({'Executable SHA-256':c.executable,'Report SHA-256':c.report,'Other cases excluded':c.other}));
        document.querySelector('#evidence').append(d);
    }
    if(lang==='en' && chosen.length) {
        const findings=[];
        for(const r of chosen) {
            const shares=r.shares?.filter(([,v])=>Number.isFinite(v)).sort((a,b)=>b[1]-a[1]);
            if(shares?.length>1 && shares[0][1]>50) {
                findings.push(shares[0][0]+' contributes '+digits(shares[0][1])+'% of the propagated variance in '+r.name+'.');
            }
            if(r.u>0 && Math.abs(r.value)<=r.u) {
                findings.push('The one-standard-uncertainty interval for '+r.name+' includes zero.');
            }
        }
        if(findings.length)notes('Interpreting uncertainty',findings,overview);
    }
    if(document.body.matches('.educational')) {
        for(const d of root.querySelectorAll('.calculation details.analysis'))d.open=true;
        index.open=true;
    }
    if(document.body.matches('.executive')) {
        const section=document.querySelector('#calculations');
        const fold=panel(section.querySelector('h2').textContent);
        section.querySelector('h2').remove();
        fold.append(...section.childNodes);
        section.append(fold);
    }
    function reveal() {
        const node=document.getElementById(location.hash.slice(1));
        if(!node || !root.contains(node))return;
        for(let parent=node.parentElement;parent;parent=parent.parentElement)if(parent.matches('details'))parent.open=true;
        node.scrollIntoView();
    }
    window.addEventListener('hashchange',reveal);
    if(location.hash)requestAnimationFrame(reveal);
    const drawer=element('dialog',undefined,'reader');
    drawer.setAttribute('aria-label',contents);
    const query=element('input');
    query.type='search';query.placeholder=search;query.setAttribute('aria-label',search);
    const matches=element('div');
    const sections=[[saved,'overview'],[checks,'references'],['Experiment','lab'],['Surface sequence','sequence'],[charts,'figures'],[results,'calculations'],[record,'evidence']]
        .filter(([,id])=>id==='lab' ? document.body.matches('.interactive,.laboratory') : document.getElementById(id)?.childElementCount);
    const entries=[...sections,...Array.from(figures,f=>[f.querySelector('figcaption span').textContent,f.id]),
        ...run.results.map(r=>['L'+r.line+'   '+r.name+'   ·   '+r.text,'result-'+r.line])];
    query.oninput=()=>{
        const term=query.value.toLowerCase().trim();
        const items=entries.filter(([name])=>name.toLowerCase().includes(term));
        matches.replaceChildren(...items.slice(0,150).map(([name,id])=>link(name,id)));
        if(!items.length)matches.append(element('p',empty));
    };
    drawer.append(action(close,()=>drawer.close()),element('h2',contents),query,matches);
    drawer.addEventListener('click',e=>{
        if(e.target.closest('a')){drawer.close();requestAnimationFrame(reveal);}
    });
    query.onkeydown=e=>{if(e.key==='Enter')matches.querySelector('a')?.click()};
    document.body.append(drawer);
    const menu=action(contents,()=>{query.value='';query.oninput();drawer.showModal();query.focus()});
    const dark=action(night,()=>dark.setAttribute('aria-pressed',document.documentElement.classList.toggle('night')));
    dark.setAttribute('aria-pressed','false');
    const slides=action(present,()=>presentationMode(root,slides));
    nav.querySelector('.brand').after(menu,slides,dark);
    document.addEventListener('keydown',e=>{
        if(e.key==='/' && !e.ctrlKey && !e.altKey && !e.metaKey && !e.target.closest('input,textarea,select,[contenteditable]') && !document.querySelector('dialog[open]')){
            e.preventDefault();menu.click();
        }
    });
    // Include the evidence behind the verdicts, then restore the reader's choices.
    const expandedForPrint = new Set();
    window.addEventListener('beforeprint',()=>{
        for(const section of document.querySelectorAll('#references:not([open]), #evidence details:not([open])')) {
            expandedForPrint.add(section);
            section.open=true;
        }
    });
    window.addEventListener('afterprint',()=>{
        for(const section of expandedForPrint)section.open=false;
        expandedForPrint.clear();
    });
    if(document.body.matches('.presentation') && !location.hash)slides.click();
})();


function presentationMode(root, button) {
  if (button.getAttribute('aria-expanded') === 'true') return; // already open

  const SEL = 'header, aside, .calculation, .latex-prose, figure, #overview';
  // Keep only outermost matches so nested figures travel with their parent.
  const nodes = [...root.querySelectorAll(SEL)].filter(el => !el.parentElement.closest(SEL));
  if (!nodes.length) return;

  const mk = (tag, props = {}, text = '') => {
    const e = document.createElement(tag);
    Object.assign(e, props);
    if (text) e.textContent = text;
    return e;
  };

  const prev = mk('button', { type: 'button' }, previousLabel);
  const next = mk('button', { type: 'button' }, nextLabel);
  const count = mk('span');
  count.setAttribute('aria-live', 'polite');
  const close = mk('button', { type: 'button' }, closeLabel);
  const bar = mk('div');
  bar.append(prev, count, next, close);
  const stage = mk('div');
  const dialog = mk('dialog', {className:'deck'});
  dialog.setAttribute('aria-label', 'Presentation mode');
  dialog.append(bar, stage);
  dialog.addEventListener('click',event=>{
    const anchor=event.target.closest('a[href^="#"]');
    if(!anchor)return;
    event.preventDefault();
    dialog.addEventListener('close',()=>{
        location.hash=anchor.hash;
        window.dispatchEvent(new Event('hashchange'));
    },{once:true});
    dialog.close();
  });

  // Move the real nodes; listeners stay attached because the nodes are not cloned.
  // A comment placeholder marks each original spot in root so order can be restored.
  const slides = nodes.map(node => {
    const ph = document.createComment('slide-placeholder');
    node.before(ph);
    const sec = mk('section');
    sec.setAttribute('aria-roledescription', 'slide');
    sec.append(node);
    stage.append(sec);
    return { node, ph, sec };
  });

  let cur = 0;
  const show = i => {
    cur = Math.max(0, Math.min(slides.length - 1, i));
    slides.forEach((s, k) => {
      s.sec.hidden = k !== cur;
      s.sec.setAttribute('aria-label', `Slide ${k + 1} of ${slides.length}`);
    });
    count.textContent = `${cur + 1} / ${slides.length}`;
    stage.scrollTop=0;
    prev.disabled = cur === 0;
    next.disabled = cur === slides.length - 1;
  };

  const exit = () => {
    // Put each node back before its placeholder; iterating in document order keeps sequence.
    slides.forEach(({ node, ph }) => {
      ph.parentNode.insertBefore(node, ph);
      ph.remove();
    });
    window.removeEventListener('beforeprint',preparePrint);
    dialog.remove();
    button.setAttribute('aria-expanded', 'false');
    button.focus();
  };

  const keyMove = { ArrowRight: 1, ArrowDown: 1, PageDown: 1, ArrowLeft: -1, ArrowUp: -1, PageUp: -1 };
  dialog.addEventListener('keydown', e => {
    if (e.target.closest('input, textarea, select, [contenteditable]')) return;
    if (Object.hasOwn(keyMove,e.key)) { e.preventDefault(); show(cur + keyMove[e.key]); }
    else if (e.key === 'Home') { e.preventDefault(); show(0); }
    else if (e.key === 'End') { e.preventDefault(); show(slides.length - 1); }
  });

  prev.addEventListener('click', () => show(cur - 1));
  next.addEventListener('click', () => show(cur + 1));
  close.addEventListener('click', () => dialog.close());
  const preparePrint=()=>{if(dialog.open){dialog.close();exit();}};
  window.addEventListener('beforeprint',preparePrint);
  dialog.addEventListener('close', ()=>{if(dialog.isConnected)exit()}, { once: true }); // Esc fires this natively

  document.body.append(dialog);
  button.setAttribute('aria-expanded', 'true');
  show(0);
  dialog.showModal(); // makes the rest of the page inert
}

(() => {
  'use strict';

  const results = (typeof run !== 'undefined' && run && Array.isArray(run.results))
    ? run.results
    : [];
  if (!results.length) return;

  const byLine = new Map();
  for (const r of results) {
    if (r && Number.isFinite(r.line)) byLine.set(r.line, r);
  }

  function el(tag, text, cls) {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = String(text);
    return n;
  }

  function clip(str, max) {
    const s = String(str == null ? '' : str).trim();
    return s.length > max ? s.slice(0, max - 1) + '…' : s;
  }

  function formatVal(r) {
    if (r.text != null && String(r.text).trim() !== '') return String(r.text).trim();
    const num = typeof digits === 'function' ? digits(r.value) : String(r.value ?? '—');
    return r.unit ? `${num} ${r.unit}` : num;
  }

  function validParents(r) {
    if (!r || !Array.isArray(r.parents)) return [];
    const seen = new Set();
    const out = [];
    for (const p of r.parents) {
      if (Number.isFinite(p) && p !== r.line && byLine.has(p) && !seen.has(p)) {
        seen.add(p);
        out.push(p);
      }
    }
    return out;
  }

  function renderTraces() {
    for (const r of results) {
      if (!r || !Number.isFinite(r.line) || !Array.isArray(r.trace) || !r.trace.length) continue;
      const steps = r.trace.filter(s => s && (s.formula || s.substituted));
      if (!steps.length) continue;

      const card = document.getElementById(`result-${r.line}`);
      if (!card) continue;

      let details = card.querySelector('details.analysis');
      if (!details) {
        details = typeof panel === 'function' ? panel('Derivation', false) : el('details', null, 'analysis');
        if (!details.querySelector('summary')) details.append(el('summary', 'Derivation'));
        card.append(details);
      }
      if (details.querySelector('.derivation-trace')) continue;

      const wrap = el('section', null, 'dep-trace-wrap');
      wrap.append(el('h4', 'Derivation trace', 'dep-trace-heading'));
      const ol = el('ol', null, 'derivation-trace');

      steps.forEach((step, idx) => {
        const li = el('li', null, 'dep-trace-step');
        li.append(el('span', String(idx + 1), 'dep-trace-index'));
        const body = el('div', null, 'dep-trace-body');
        if (step.formula) {
          body.append(el('code', String(step.formula), 'dep-trace-formula'));
        }
        if (step.substituted && step.substituted !== step.formula) {
          body.append(el('code', String(step.substituted), 'dep-trace-sub'));
        }
        li.append(body);
        ol.append(li);
      });

      wrap.append(ol);
      details.append(wrap);
    }
  }

  function buildAncestorSubgraph(targetLine, maxNodes) {
    const visited = new Set([targetLine]);
    const queue = [targetLine];
    let totalFound = 1; const found = new Set([targetLine]);
    let capped = false;

    while (queue.length) {
      const cur = queue.shift();
      const parents = validParents(byLine.get(cur));
      for (const p of parents) {
        if (visited.has(p)) continue;
        if (!found.has(p)) { found.add(p); totalFound++; }
        if (visited.size < maxNodes) {
          visited.add(p);
          queue.push(p);
        } else {
          capped = true;
        }
      }
    }

    const nodes = Array.from(visited);
    const edges = [];
    const inParents = new Map();
    for (const id of nodes) inParents.set(id, []);

    for (const id of nodes) {
      for (const p of validParents(byLine.get(id))) {
        if (visited.has(p)) {
          edges.push([p, id]);
          inParents.get(id).push(p);
        }
      }
    }

    const layer = new Map();
    const visiting = new Set();
    function computeLayer(id) {
      if (layer.has(id)) return layer.get(id);
      if (visiting.has(id)) return 0;
      visiting.add(id);
      let d = 0;
      for (const p of inParents.get(id)) {
        d = Math.max(d, computeLayer(p) + 1);
      }
      visiting.delete(id);
      layer.set(id, d);
      return d;
    }
    for (const id of nodes) computeLayer(id);

    const columns = [];
    for (const id of nodes) {
      const col = layer.get(id);
      if (!columns[col]) columns[col] = [];
      columns[col].push(id);
    }
    for (const col of columns) {
      if (col) col.sort((a, b) => a - b);
    }

    return { nodes, edges, columns, capped, totalFound };
  }

  function jumpToResult(line) {
    const target = document.getElementById(`result-${line}`);
    if (!target) return;
    target.scrollIntoView({ behavior: 'smooth', block: 'center' });
    target.classList.remove('dep-flash');
    void target.offsetWidth;
    target.classList.add('dep-flash');
    if (!target.hasAttribute('tabindex')) target.setAttribute('tabindex', '-1');
    target.focus({ preventScroll: true });
  }

  function renderSvgGraph(container, statusEl, targetLine) {
    while (container.firstChild) container.removeChild(container.firstChild);

    const MAX_NODES = 40;
    const { nodes, edges, columns, capped, totalFound } = buildAncestorSubgraph(targetLine, MAX_NODES);
    const target = byLine.get(targetLine);

    const NODE_W = 196;
    const NODE_H = 66;
    const COL_GAP = 72;
    const ROW_GAP = 22;
    const PAD_X = 28;
    const PAD_Y = 28;

    const maxRows = Math.max(1, ...columns.map(c => (c ? c.length : 0)));
    const width = PAD_X * 2 + columns.length * NODE_W + Math.max(0, columns.length - 1) * COL_GAP;
    const height = PAD_Y * 2 + maxRows * NODE_H + Math.max(0, maxRows - 1) * ROW_GAP;

    const pos = new Map();
    columns.forEach((col, ci) => {
      if (!col) return;
      const colH = col.length * NODE_H + Math.max(0, col.length - 1) * ROW_GAP;
      const startY = PAD_Y + (height - PAD_Y * 2 - colH) / 2;
      const x = PAD_X + ci * (NODE_W + COL_GAP);
      col.forEach((id, ri) => {
        pos.set(id, { x, y: startY + ri * (NODE_H + ROW_GAP) });
      });
    });

    const svg = graphic('svg', {
      class: 'dep-svg',
      viewBox: `0 0 ${width} ${height}`,
      width: String(width),
      height: String(height),
      role: 'img',
      'aria-label': `Dependency graph for line ${targetLine} ${target?.name || ''}`.trim()
    });

    const title = graphic('title', {});
    title.textContent = `Ancestor dependency graph for L${targetLine} (${target?.name || 'result'}): ${nodes.length} nodes, ${edges.length} links.`;
    svg.append(title);

    const defs = graphic('defs', {});
    const marker = graphic('marker', {
      id: 'dep-arrow',
      viewBox: '0 0 10 10',
      refX: '9',
      refY: '5',
      markerWidth: '7',
      markerHeight: '7',
      orient: 'auto-start-reverse'
    });
    marker.append(graphic('path', { d: 'M 0 1.5 L 10 5 L 0 8.5 z', fill: '#0f766e' }));
    defs.append(marker);
    svg.append(defs);

    svg.append(graphic('rect', {
      x: '0',
      y: '0',
      width: String(width),
      height: String(height),
      fill: '#ffffff'
    }));

    const edgeGroup = graphic('g', { class: 'dep-edges', fill: 'none' });
    for (const [from, to] of edges) {
      const a = pos.get(from);
      const b = pos.get(to);
      if (!a || !b) continue;
      const x1 = a.x + NODE_W;
      const y1 = a.y + NODE_H / 2;
      const x2 = b.x - 2;
      const y2 = b.y + NODE_H / 2;
      const dx = Math.max(28, (x2 - x1) * 0.48);
      const d = `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
      edgeGroup.append(graphic('path', {
        d,
        class: 'dep-edge',
        'marker-end': 'url(#dep-arrow)'
      }));
    }
    svg.append(edgeGroup);

    const nodeGroup = graphic('g', { class: 'dep-nodes' });
    for (const id of nodes) {
      const r = byLine.get(id);
      const p = pos.get(id);
      if (!r || !p) continue;
      const isTarget = id === targetLine;
      const g = graphic('g', {
        class: isTarget ? 'dep-node dep-node-target' : 'dep-node',
        transform: `translate(${p.x},${p.y})`,
        tabindex: '0',
        role: 'link',
        'aria-label': `Line ${id}: ${r.name || 'Unnamed'}, value ${formatVal(r)}`
      });

      const tip = graphic('title', {});
      tip.textContent = `L${id} — ${r.name || 'Unnamed'}\nValue: ${formatVal(r)}${r.dimension ? `\nDimension: ${r.dimension}` : ''}`;
      g.append(tip);

      g.append(graphic('rect', {
        width: String(NODE_W),
        height: String(NODE_H),
        rx: '6',
        ry: '6',
        class: 'dep-node-box'
      }));

      const lineTxt = graphic('text', { x: '10', y: '18', class: 'dep-node-line' });
      lineTxt.textContent = `L${id}`;
      g.append(lineTxt);

      const nameTxt = graphic('text', { x: '10', y: '37', class: 'dep-node-name' });
      nameTxt.textContent = clip(r.name || `Result ${id}`, 24);
      g.append(nameTxt);

      const valTxt = graphic('text', { x: '10', y: '54', class: 'dep-node-val' });
      valTxt.textContent = clip(formatVal(r), 26);
      g.append(valTxt);

      g.addEventListener('click', () => jumpToResult(id));
      g.addEventListener('keydown', e => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          jumpToResult(id);
        }
      });

      nodeGroup.append(g);
    }
    svg.append(nodeGroup);
    container.append(svg);

    const summary = `Showing ${nodes.length} node${nodes.length === 1 ? '' : 's'} and ${edges.length} dependency link${edges.length === 1 ? '' : 's'} for L${targetLine}.`;
    statusEl.textContent = capped
      ? `${summary} Capped at ${MAX_NODES} nearest ancestors (${totalFound} discovered).`
      : summary;
  }

  function renderDependencyMap() {
    const derived = results.filter(r => r && Number.isFinite(r.line) && validParents(r).length > 0);
    if (!derived.length) return;
    if (document.getElementById('dependency-map')) return;

    const anchor = document.getElementById('review') || document.getElementById('overview');
    if (!anchor || !anchor.parentNode) return;

    const details = el('details', null, 'dep-map');
    details.id = 'dependency-map';

    const summary = el('summary', 'Dependency graph', 'dep-summary');
    details.append(summary);

    const controls = el('div', null, 'dep-controls');

    const searchWrap = el('div', null, 'dep-field');
    const searchLabel = el('label', 'Filter outputs', 'dep-label');
    searchLabel.htmlFor = 'dep-search';
    const searchInput = el('input', null, 'dep-search');
    searchInput.id = 'dep-search';
    searchInput.type = 'search';
    searchInput.placeholder = 'Search line or name…';
    searchInput.setAttribute('autocomplete', 'off');
    searchWrap.append(searchLabel, searchInput);

    const selectWrap = el('div', null, 'dep-field dep-field-select');
    const selectLabel = el('label', 'Target result', 'dep-label');
    selectLabel.htmlFor = 'dependency-target';
    const select = el('select', null, 'dep-select');
    select.id = 'dependency-target';
    selectWrap.append(selectLabel, select);

    controls.append(searchWrap, selectWrap);

    const status = el('p', '', 'dep-status');
    status.setAttribute('aria-live', 'polite');

    const viewport = el('div', null, 'dep-viewport');

    details.append(controls, status, viewport);
    anchor.insertAdjacentElement('afterend', details);

    function populateOptions(query) {
      const q = (query || '').trim().toLowerCase();
      const prev = Number(select.value);
      while (select.firstChild) select.removeChild(select.firstChild);

      const matches = derived.filter(r => {
        if (!q) return true;
        const hay = `l${r.line} ${r.line} ${r.name || ''} ${formatVal(r)}`.toLowerCase();
        return hay.includes(q);
      });

      if (!matches.length) {
        const opt = el('option', 'No matching derived results');
        opt.value = '';
        opt.disabled = true;
        opt.selected = true;
        select.append(opt);
        while (viewport.firstChild) viewport.removeChild(viewport.firstChild);
        status.textContent = 'No derived results match the current filter.';
        return;
      }

      for (const r of matches) {
        const opt = el('option', `L${r.line} — ${r.name || 'Unnamed'} (${clip(formatVal(r), 24)})`);
        opt.value = String(r.line);
        select.append(opt);
      }

      const nextLine = matches.some(r => r.line === prev)
        ? prev
        : matches[matches.length - 1].line;
      select.value = String(nextLine);
      renderSvgGraph(viewport, status, nextLine);
    }

    searchInput.addEventListener('input', () => populateOptions(searchInput.value));
    select.addEventListener('change', () => {
      const line = Number(select.value);
      if (Number.isFinite(line)) renderSvgGraph(viewport, status, line);
    });

    populateOptions('');
    if (document.body.matches('.engineering,.educational')) {
      const svg = viewport.querySelector('svg');
      const w = Number(svg?.getAttribute('width')), h = Number(svg?.getAttribute('height'));
      if (w > 0 && w <= 1250 && h > 0 && h <= 620) {
        const d = viewport.closest('details');
        if (d) d.open = true;
      }
    }
  }

  renderTraces();
  renderDependencyMap();
})();

(()=>{
if(typeof run=='undefined')return;
const $=id=>document.getElementById(id),Q=s=>[...document.querySelectorAll(s)],
E=(t,x,p)=>Object.assign(document.createElement(t),{textContent:x||''},p),
D={en:['Contents','Figures','Equations','Page','Eq.','Fig.'],es:['Contenido','Figuras','Ecuaciones','Página','Ec.','Fig.'],
fr:['Sommaire','Figures','Équations','Page','Éq.','Fig.'],de:['Inhalt','Abbildungen','Gleichungen','Seite','Gl.','Abb.']},
[cT,fT,eT,pT,eqL,fgL]=D[document.documentElement.lang.slice(0,2)]||D.en,
eqn=n=>$('result-'+n)?.querySelector('.latex-eq-num')?.textContent.trim(),
S=[],by=Object.create(null);
let cols;
run.results.forEach(r=>{if(!r.name)return;by[r.name]=r.name in by?null:r.line;});
Q('#source li').forEach(li=>{
 const m=/^\s*#\s*@(section|columns):\s*(.+?)\s*$/.exec(li.textContent);
 if(m)m[1]=='columns'?cols=m[2]:S.push({n:+li.id.slice(1),t:m[2]});
});
const I=[...Q('.calculation[data-line]').map(e=>({e,n:+e.dataset.line})),
 ...Q('figure[id^=figure-]').map(e=>({e,n:+(e.querySelector('a.origin')?.hash||'').slice(2)}))].sort((a,b)=>a.n-b.n);
S.forEach((s,i)=>I.find(x=>x.n>s.n)?.e.before(E('h3',s.t,{className:'sec',id:'sec-'+i})));
if(cols=='2'&&Q('.calculation').length>3)$('calculations').classList.add('cols2');
// cross references: text nodes in prose only, never inside KaTeX
const w=document.createTreeWalker(document.body,4),T=[];
for(let n;n=w.nextNode();)
 if(/\[(eq|fig):/.test(n.data)&&n.parentElement.closest('.latex-prose')&&!n.parentElement.closest('.katex'))T.push(n);
T.forEach(n=>{
 const f=document.createDocumentFragment();let i=0;
 n.data.replace(/\[(eq|fig):([^\]\s]+)\]/g,(m,k,v,o)=>{
  const q=k=='eq',h=q?by[v]&&'#result-'+by[v]:$('figure-'+v)&&'#figure-'+v;
  f.append(n.data.slice(i,o));i=o+m.length;
  f.append(h?E('a',(q?eqL:fgL)+' '+(q&&eqn(by[v])||v),{href:h,className:'xr'}):m);
 });
 f.append(n.data.slice(i));n.replaceWith(f);
});
// print-only contents and index
const ol=(a,c)=>{
 const o=E('ol','',{className:c||''});
 a.forEach(([h,x,k])=>{const l=E('li','',{className:k||''});l.append(E('a',x,{href:h}));o.append(l)});
 return o;
},
hid=e=>!e||e.closest('[hidden],dialog,#lab')||(document.body.classList.contains('executive')&&e.closest('#calculations details:not([open])')),
heads=Q('main h2,main h3.sec').filter(h=>!hid(h)&&!h.closest('#figures,#sequence'))
 .map((h,i)=>{h.id=h.id||'h-'+i;return['#'+h.id,(h.firstChild||h).textContent.trim(),h.tagName=='H3'?'s':'']}).filter(a=>a[1]),
figs=Q('figure[id^=figure-]').filter(f=>!hid(f)).map(f=>{const s=f.querySelector('figcaption span')?.cloneNode(true);s?.querySelector('strong')?.remove();const t=(s?.textContent||'').trim().slice(0,70);return['#'+f.id,fgL+' '+f.id.slice(7)+(t?' — '+t:'')]}),
eqs=run.results.filter(r=>r.name&&!hid($('result-'+r.line))).map(r=>['#result-'+r.line,((eqn(r.line)||'')+' '+r.name).trim()]).filter(a=>a[1]);
if(I.length>5||S.length>1){
 const t=E('div','',{id:'ptoc'});
 t.append(E('p',cT,{className:'t'}),ol(heads));
 if(figs.length)t.append(E('p',fT,{className:'t'}),ol(figs));
 if(eqs.length>1&&eqs.length<41)t.append(E('p',eT,{className:'t'}),ol(eqs,'e'));
 ($('overview')||document.querySelector('main>section')).before(t);
}
// running header and footer
const q=s=>JSON.stringify(String(s).replace(/[\r\n]+/g,' ')),
ti=($('top').querySelector('.paper-title')?.textContent||document.title).trim().slice(0,80),
dc=(document.querySelector('.eyebrow')?.textContent||'').trim().slice(0,60);
document.head.append(E('style',`@page{@top-left{content:${q(ti)}}@top-right{content:${q(dc)}}@bottom-left{content:${q('Physure v'+run.version+' · SHA-256 '+String(run.sha256).slice(0,12))}}@bottom-right{content:${q(pT+' ')} counter(page) " / " counter(pages)}}@page :first{@top-left{content:none}@top-right{content:none}}`));
})();
