function decode64(text) {
    return new TextDecoder().decode(Uint8Array.from(atob(text), c => c.charCodeAt(0)));
}
function digits(n) {
    return Number.isFinite(n) ? String(Number(n.toPrecision(7))) : '—';
}
function graphic(tag, attrs) {
    const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [k,v] of Object.entries(attrs)) node.setAttribute(k,v);
    return node;
}
function panel(title, open=false) {
    const d = element('details', undefined, 'analysis');
    d.append(element('summary', title));
    d.open = open;
    return d;
}
function facts(pairs) {
    const list = element('dl',undefined,'facts');
    for (const [k,v] of Object.entries(pairs)) {
        if (v == null || v === '') continue;
        list.append(element('dt',k),element('dd',v));
    }
    return list;
}
function bars(entries) {
    const box = element('div', undefined, 'shares');
    for (const [name, percent] of entries) {
        const line = element('div');
        const meter = element('meter');
        meter.max = 100;
        meter.value = percent;
        meter.setAttribute('aria-label',name);
        line.append(element('span',name),meter,element('b',digits(percent)+'%'));
        box.append(line);
    }
    return box;
}
function histogram(data) {
    const box = element('div',undefined,'distribution');
    const svg = graphic('svg',{viewBox:'0 0 480 116',role:'img','aria-label':'Monte Carlo samples by value'});
    const peak = Math.max(...data.bins);
    data.bins.forEach((count,i) => {
        const h = 110 * count / peak;
        const rect = graphic('rect',{x:i*20,y:112-h,width:19,height:h,fill:'#00796f'});
        const text = graphic('title',{});
        text.textContent = count + ' draws';
        rect.append(text);
        svg.append(rect);
    });
    box.append(element('b', 'Monte Carlo · '+data.count+' draws'),svg,
        element('small', digits(data.lo)+' … '+digits(data.hi)),
        element('p','Empirical P2.5 / P50 / P97.5   '+data.percentiles.map(digits).join('   /   ')));
    return box;
}
function explain() {
    const review = document.querySelector('#review');
    const engineering = document.body.classList.contains('engineering');
    if (run.warnings.length) {
        const alert = panel('Review findings · '+run.warnings.length,true);
        for (const finding of run.warnings) alert.append(element('p',finding));
        review.append(alert);
    }
    const uncertain = run.results.filter(r => r.u > 0);
    if (uncertain.length) {
        const section = panel('Measurement uncertainty · '+uncertain.length,engineering);
        section.append(element('p','Intervals are ±1 standard uncertainty. Each bar uses its own unit and scale.'));
        for (const r of uncertain) {
            const line = element('div',undefined,'interval');
            const ref = element('a',r.name);
            ref.href = '#result-'+r.line;
            const band = element('div');
            band.append(element('span', digits(r.value-r.u)),element('b',r.text),element('span',digits(r.value+r.u)));
            line.append(ref,band,element('small', r.value === 0 ? 'Relative u undefined' : digits(100*r.u/Math.abs(r.value))+'%'));
            section.append(line);
        }
        review.append(section);
    }
    for (const r of run.results) {
        const calc = document.querySelector('.calculation[data-line="'+r.line+'"]');
        if (!calc) continue;
        calc.id = 'result-'+r.line;
        const d = panel(r.substitution ? 'Derivation and units' : 'Units and precision', engineering);
        d.append(facts({
            'Substitution': r.substitution,
            'Dimension expression': r.dimensions,
            'Result dimension': r.dimension,
            'Base representation': r.base,
            'Standard uncertainty': r.u > 0 ? digits(r.u)+' '+r.unit : null,
            'Propagation': r.u > 0 ? r.backend : null,
            '95% expanded uncertainty': r.factor ? '±'+digits(r.expanded)+' '+r.unit+'   (k = '+digits(r.factor)+')' : null
        }));
        if (r.shares?.length > 1) d.append(element('b','Contributions to variance'),bars(r.shares));
        if (r.distribution) d.append(histogram(r.distribution));
        calc.append(d);
    }
    const evidence = document.querySelector('#evidence');
    evidence.append(element('h2','Run record'),facts({
        Engine:'Physure '+run.version+' · '+(run.commit || 'build ID unavailable'),
        Checks: run.warnings.length ? run.warnings.length+' findings' : 'Execution completed · no static findings',
        Propagation:run.mode,
        'Monte Carlo seed':run.seed ?? 'Random · exact replay unavailable',
        'Source SHA-256':run.sha256,
        'Catalog SHA-256':run.catalog,
        Configuration:run.seal ? 'Frozen · validated at startup' : 'Unfrozen',
        'Content SHA-256':run.seal?.content,
        'Seal SHA-256':run.seal?.seal
    }));
    for (const [heading,obj] of [['Run settings',run.settings],['Catalog constants named in source',run.constants],
        ['Direct imports · local file SHA-256',run.dependencies],['Frozen source fingerprints',run.seal?.sources]]) {
        if (!obj || !Object.keys(obj).length) continue;
        const d = panel(heading);
        d.append(facts(obj)); evidence.append(d);
    }
}

// Work in the original SVG coordinate system so a readout always refers to
// a measured point, even after zooming or fitting the page to a phone.
function curveTools(figure,svg,headers,rows) {
    const points = svg.querySelector('polyline').points;
    if (points.length !== rows.length) return;
    const tools = element('div',undefined,'plot-actions');
    const out = element('output');
    const mark = graphic('g',{'pointer-events':'none',stroke:'#b15010','stroke-dasharray':'4 3'});
    const x = graphic('line',{y1:40,y2:300}), y = graphic('line',{x1:80,x2:555});
    mark.append(x,y); svg.append(mark);
    let pos = 0, zoom = 1, pinned = false;
    const pick = element('input');
    pick.type='range'; pick.min=0; pick.max=rows.length-1; pick.value=0;
    pick.setAttribute('aria-label','Inspect sample');
    function select(i) {
        pos=i; pick.value=i;
        const pt=points.getItem(i);
        for (const k of ['1','2']) { x.setAttribute('x'+k,pt.x); y.setAttribute('y'+k,pt.y); }
        out.textContent = '#'+(i+1)+'   '+rows[i].map((v,j)=>headers[j]+' '+digits(v)).join('  ·  ');
    }
    const setZoom = amount => {
        zoom = Math.max(1,Math.min(8,amount));
        const pt = points.getItem(pos);
        const w = 600/zoom, h = 350/zoom;
        svg.setAttribute('viewBox',[Math.max(0,Math.min(600-w,pt.x-w/2)),Math.max(0,Math.min(350-h,pt.y-h/2)),w,h].join(' '));
    };
    const inspect = e => {
        const pt = new DOMPoint(e.clientX,e.clientY).matrixTransform(svg.getScreenCTM().inverse());
        let best=Infinity, index=0;
        for (let i=0;i<points.length;i++) {
            const p=points.getItem(i), distance=Math.hypot(p.x-pt.x,p.y-pt.y);
            if(distance<best){best=distance;index=i;}
        }
        select(index);
    };
    svg.onpointermove=e=>{if(!pinned)inspect(e)};
    svg.onclick=e=>{inspect(e);pinned=!pinned};
    pick.oninput=()=>{select(+pick.value);setZoom(zoom)};
    const notes=element('div',undefined,'notes');
    const annotate=action('Annotate',()=>{
        const note=element('label',out.textContent);
        const input=element('input'); input.placeholder='Observation for this sample';
        input.oninput=()=>{note.dataset.note=input.value;};
        note.append(input,action('Remove',()=>note.remove()));
        notes.append(note);input.focus();
    });
    tools.append(action('−',()=>setZoom(zoom/2)), action('+',()=>setZoom(zoom*2)),action('Reset',()=>{pinned=false;setZoom(1)}),pick,annotate,out);
    svg.parentElement.after(tools,notes);
    select(0);
    mark.setAttribute('class','crosshair');
    window.addEventListener('beforeprint',()=>{svg.dataset.restore=zoom;setZoom(1)});
    window.addEventListener('afterprint',()=>setZoom(+svg.dataset.restore || 1));
}

// Bilinear interpolation of the same sampled field as the arrows.
// Unit-length steps trace direction, not physical elapsed time.
function fieldTools(figure,svg,rows) {
    const size=Math.sqrt(rows.length);
    if (!Number.isInteger(size) || size<2) return;
    const layer=graphic('g',{fill:'none',stroke:'#73ded6','stroke-width':1.3,opacity:.82});
    const toggle=action('Streamlines',()=>{
        if(layer.parentNode){layer.remove();toggle.setAttribute('aria-pressed','false');return;}
        toggle.setAttribute('aria-pressed','true');
        svg.append(layer);
        if(layer.childNodes.length) return;
        const velocity=(x,y,k)=>{
            const i=Math.floor(x),j=Math.floor(y),a=x-i,b=y-j;
            const at=(s,t)=>rows[s*size+t][k];
            return (1-a)*((1-b)*at(i,j)+b*at(i,j+1))+a*((1-b)*at(i+1,j)+b*at(i+1,j+1));
        };
        for(let i=1;i<size;i+=3)for(let j=1;j<size;j+=3){
            let x=i,y=j,d='';
            for(let k=0;k<320 && x>=0 && y>=0 && x<size-1 && y<size-1;k++){
                d+=(k?'L':'M')+(60+480*x/(size-1))+','+(350-300*y/(size-1));
                const u=velocity(x,y,2),v=velocity(x,y,3),len=Math.hypot(u,v);
                if(!len)break;
                const h=.095/len, mx=x+u*h/2,my=y+v*h/2;
                if(mx<0||my<0||mx>=size-1||my>=size-1) break;
                x+=velocity(mx,my,2)*h;y+=velocity(mx,my,3)*h;
            }
            layer.append(graphic('path',{d}));
        }
    });
    toggle.setAttribute('aria-pressed','false');
    const tools=element('div',undefined,'plot-actions');
    tools.append(toggle,element('small','Interpolated direction field'));
    svg.parentElement.after(tools);
}

figures.forEach((figure,i)=>enhanceFigure(figure,i));
explain();
