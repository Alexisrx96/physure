const labels = {
    en: ['Figures', 'Data', 'Compare', 'Cancel', 'Back to figures', 'Expand', 'Close', 'Next', 'Previous'],
    es: ['Figuras', 'Datos', 'Comparar', 'Cancelar', 'Volver a las figuras', 'Ampliar', 'Cerrar', 'Siguiente', 'Anterior'],
    fr: ['Figures', 'Données', 'Comparer', 'Annuler', 'Retour aux figures', 'Agrandir', 'Fermer', 'Suivant', 'Précédent'],
    de: ['Abbildungen', 'Daten', 'Vergleichen', 'Abbrechen', 'Zu den Abbildungen', 'Vergrößern', 'Schließen', 'Weiter', 'Zurück']
}[document.documentElement.lang];
const [figuresLabel, dataLabel, compareLabel, cancelLabel, backLabel, expandLabel, closeLabel, nextLabel, previousLabel] = labels;
function element(tag, text, className) {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
}
function action(text, handler) {
    const button = element('button', text);
    button.onclick = handler;
    return button;
}
function save(name, type, text) {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(new Blob([text], {type}));
    link.download = name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}
function csvHeader(label) {
    const safe = /^[\s]*[=+@-]/.test(label) ? "'" + label : label;
    return '"' + safe.replaceAll('"', '""') + '"';
}
function addData(figure, bar, headers, rows) {
    const panel = element('div', undefined, 'data-panel');
    panel.hidden = true;
    const table = element('table');
    const head = table.createTHead().insertRow();
    for (const header of ['#', ...headers]) head.append(element('th', header));
    const body = table.createTBody();
    const status = element('span');
    const limit = 50;
    let offset = 0;
    const previous = action(previousLabel, () => render(offset - limit));
    const next = action(nextLabel, () => render(offset + limit));
    function render(start) {
        offset = start;
        body.replaceChildren();
        rows.slice(start, start + limit).forEach((values, i) => {
            const tr = body.insertRow();
            tr.append(element('th', start + i + 1));
            for (const value of values) tr.insertCell().textContent = value;
        });
        previous.disabled = start === 0;
        next.disabled = start + limit >= rows.length;
        status.textContent = (start + 1) + '–' + Math.min(start + limit, rows.length) + ' / ' + rows.length;
    }
    panel.append(table);
    if (rows.length > limit) panel.append(previous, status, next);
    figure.append(panel);
    const show = action(dataLabel, () => {
        panel.hidden = !panel.hidden;
        show.setAttribute('aria-expanded', String(!panel.hidden));
        if (!panel.hidden && !body.rows.length) render(0);
    });
    show.setAttribute('aria-expanded', 'false');
    bar.append(show, action('CSV', () => {
        const csv = [headers.map(csvHeader).join(','), ...rows.map(row => row.join(','))].join('\r\n');
        save(figure.id + '.csv', 'text/csv;charset=utf-8', csv);
    }));
}
const figures = [...document.querySelectorAll('figure.latex-figure')];
const index = document.getElementById('figures');
if (figures.length > 1) {
    index.hidden = false;
    index.append(element('h2', figuresLabel + ' (' + figures.length + ')'));
    const jump = element('a', figuresLabel);
    jump.href = '#figures';
    document.querySelector('nav .brand').after(jump);
}
function enhanceFigure(figure, i) {
    const caption = figure.querySelector('figcaption');
    const bar = element('div', undefined, 'figure-tools');
    const svg = figure.querySelector('svg');
    const iframe = figure.querySelector('iframe');
    const name = caption.querySelector('span').textContent;
    if (!index.hidden && i !== undefined) {
        const entry = element('a');
        entry.href = '#' + figure.id;
        entry.append(element('b', String(i + 1).padStart(2, '0')), element('span', name.slice(name.indexOf('.') + 2, -1)));
        index.append(entry);
        const back = element('a', '↑ ' + figuresLabel);
        back.href = '#figures';
        back.setAttribute('aria-label', backLabel);
        bar.append(back);
    }
    if (svg) {
        const chart = svg.classList.contains('parallel');
        if (chart) {
            const headers = [...svg.querySelectorAll('g[transform] text:first-child')].map(n => n.textContent);
            const rows = [...svg.querySelectorAll('.sample')].map(g => [...g.querySelectorAll('circle')].map(c => c.dataset.value));
            addData(figure, bar, headers, rows);
            renderRelationships(figure, headers, rows.map(row => row.map(Number)));
            initParallel(svg);
        } else if (svg.dataset.points) {
            const rows = svg.dataset.points.split(' ').map(pair => pair.split(','));
            const headers = [svg.dataset.x, svg.dataset.y];
            if (rows[0].length === 4) headers.push('u(' + headers[0] + ')', 'u(' + headers[1] + ')');
            addData(figure, bar, headers, rows);
            curveTools(figure, svg, headers, rows.map(row => row.map(Number)));
        } else if (svg.dataset.field) {
            const rows = svg.dataset.field.split(' ').map(pair => pair.split(','));
            addData(figure, bar, ['x','y','u','v'], rows);
            fieldTools(figure, svg, rows.map(row => row.map(Number)));
        }
        bar.append(action('SVG', () => {
            const copy = svg.cloneNode(true);
            copy.removeAttribute('data-points');
            copy.querySelector('.crosshair')?.remove();
            copy.querySelectorAll('.sample').forEach(row=>row.style.removeProperty('display'));
            if (svg.classList.contains('curve')) copy.setAttribute('viewBox','0 0 600 350');
            copy.setAttribute('width', copy.viewBox.baseVal.width);
            copy.setAttribute('height', copy.viewBox.baseVal.height);
            save(figure.id + '.svg', 'image/svg+xml', new XMLSerializer().serializeToString(copy));
        }));
    }
    if (iframe) {
        const link = element('a', 'HTML');
        link.download = figure.id + '.html';
        link.href = iframe.src;
        bar.append(link);
        const html = decode64(iframe.src.split(',')[1]);
        const metadata = html.match(/<script id="physure-grid" type="application\/json">([^<]+)/);
        if (metadata) {
            const [x, y, z] = JSON.parse(metadata[1]);
            const labels = [...html.matchAll(/<em style="color:#64748b">\(([^<]+)\)<\/em>/g)].map(m => m[1]);
            if (labels.length === 3 && x.length * y.length === z.length) {
                addData(figure, bar, labels, z.map((v,k) => [x[k % x.length],y[Math.floor(k / x.length)],v]));
                renderSurfaceTools(figure, {x,y,z,labels});
            }
        }
    }
    if (figure.requestFullscreen && document.fullscreenEnabled) {
        const expand = action(expandLabel, async () => {
            try {
                if (document.fullscreenElement) await document.exitFullscreen();
                else await figure.requestFullscreen();
            } catch { expand.hidden = true; }
        });
        figure.onfullscreenchange = () => {
            expand.textContent = document.fullscreenElement === figure ? closeLabel : expandLabel;
        };
        bar.append(expand);
    }
    caption.append(bar);
}
