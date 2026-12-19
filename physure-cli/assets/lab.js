// Only the interactive theme carries a runtime. No network, eval, or native plugins.
// Isolate traps, expensive loops and abandoned slider updates in disposable workers.
async function inflate(encoded) {
    const bytes=Uint8Array.from(atob(encoded), c=>c.charCodeAt(0));
    const stream=new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'));
    return new Response(stream).arrayBuffer();
}
async function startLab() {
    const lab=document.querySelector('#lab');
    lab.append(element('h2','Experiment'));
    const status=element('p','Checking the saved calculation against the embedded engine…','status');
    status.role='status';
    lab.append(status);
    if(run.ambiguous) {
        status.textContent='Replay unavailable. Use one statement per line to enable experiments. Saved results remain available below.';return;
    }
    if(!run.inputs.length || !run.results.length) {
        status.textContent='No scalar literal assignments to vary. The saved run is available below.';return;
    }
    if(runtime.version!==run.version || run.seed===null || run.seal || run.customCatalog || run.samples>100000 ||
       Object.values(run.dependencies).some(d=>d!=='Built in')) {
        status.textContent='Replay unavailable for this runtime, seed, configuration or external dependency. Saved results remain available below.';return;
    }
    const [glue,wasm]=await Promise.all([inflate(runtime.glue),inflate(runtime.wasm)]);
    const workerCode = String.raw`
    let source, defaults;
    self.onmessage = ({data})=>{
        try {
            if(data.init) {
                wasm_bindgen.initSync({module:data.wasm});
                source=data.source; defaults=data.defaults;
            }
            const planLab = src => {
                const bad = { ok: false };
                const lines = src.split(/\r?\n/);
                if (lines.length > 500) return bad;

                const defs = new Map();
                const stmts = [];

                const parseExpr = rhs => {
                    if (/[+-][ \t]*[+-]/.test(rhs)) return null;
                    const tokens = [];
                    let i = 0;
                    while (i < rhs.length) {
                        const ch = rhs[i];
                        if (ch === ' ' || ch === '\t') {
                            i++;
                            continue;
                        }
                        if (ch >= '0' && ch <= '9') {
                            let j = i + 1;
                            while (j < rhs.length && rhs[j] >= '0' && rhs[j] <= '9') j++;
                            if (rhs[j] === '.') {
                                j++;
                                const fracStart = j;
                                while (j < rhs.length && rhs[j] >= '0' && rhs[j] <= '9') j++;
                                if (j === fracStart) return null;
                            }
                            if (j < rhs.length && (rhs[j] === '.' || /[A-Za-z_]/.test(rhs[j]))) return null;
                            tokens.push({ type: 'num' });
                            i = j;
                            continue;
                        }
                        if (/[A-Za-z_]/.test(ch)) {
                            let j = i + 1;
                            while (j < rhs.length && /[A-Za-z0-9_]/.test(rhs[j])) j++;
                            const name = rhs.slice(i, j);
                            if (!defs.has(name)) return null;
                            tokens.push({ type: 'id', name });
                            i = j;
                            continue;
                        }
                        if ('+-*/^()'.includes(ch)) {
                            tokens.push({ type: 'op', value: ch });
                            i++;
                            continue;
                        }
                        return null;
                    }
                    if (!tokens.length) return null;

                    let pos = 0;
                    const deps = new Set();
                    const peek = () => tokens[pos];
                    const matchOp = ops => {
                        const tok = peek();
                        if (tok && tok.type === 'op' && ops.includes(tok.value)) {
                            pos++;
                            return tok.value;
                        }
                        return null;
                    };

                    const parseAdd = () => {
                        if (!parseMul()) return false;
                        while (matchOp('+-')) {
                            if (!parseMul()) return false;
                        }
                        return true;
                    };

                    const parseMul = () => {
                        if (!parsePow()) return false;
                        while (matchOp('*/')) {
                            if (!parsePow()) return false;
                        }
                        return true;
                    };

                    const parsePow = () => {
                        if (!parseUnary()) return false;
                        if (matchOp('^')) {
                            return parsePow();
                        }
                        return true;
                    };

                    const parseUnary = () => {
                        if (matchOp('+-')) {
                            return parseUnary();
                        }
                        return parsePrimary();
                    };

                    const parsePrimary = () => {
                        const tok = peek();
                        if (!tok) return false;
                        if (tok.type === 'num') {
                            pos++;
                            return true;
                        }
                        if (tok.type === 'id') {
                            deps.add(tok.name);
                            pos++;
                            return true;
                        }
                        if (matchOp('(')) {
                            if (!parseAdd()) return false;
                            return Boolean(matchOp(')'));
                        }
                        return false;
                    };

                    if (!parseAdd() || pos !== tokens.length) return null;
                    return deps;
                };

                for (let i = 0; i < lines.length; i++) {
                    const hash = lines[i].indexOf('#');
                    const body = (hash === -1 ? lines[i] : lines[i].slice(0, hash)).trim();
                    if (!body) continue;

                    const m = /^([A-Za-z_][A-Za-z0-9_]*)[ \t]*=[ \t]*(.+)$/.exec(body);
                    if (!m || defs.has(m[1])) return bad;

                    const deps = parseExpr(m[2]);
                    if (!deps) return bad;

                    const idx = stmts.length;
                    defs.set(m[1], idx);
                    stmts.push({ line: i + 1, deps });
                }

                if (stmts.length < 2) return bad;

                const parent = stmts.map((_, i) => i);
                const find = x => {
                    while (parent[x] !== x) {
                        parent[x] = parent[parent[x]];
                        x = parent[x];
                    }
                    return x;
                };
                const union = (a, b) => {
                    const ra = find(a);
                    const rb = find(b);
                    if (ra !== rb) parent[rb] = ra;
                };

                for (let i = 0; i < stmts.length; i++) {
                    for (const dep of stmts[i].deps) {
                        union(i, defs.get(dep));
                    }
                }

                const groups = new Map();
                for (let i = 0; i < stmts.length; i++) {
                    const root = find(i);
                    if (!groups.has(root)) groups.set(root, []);
                    groups.get(root).push(stmts[i].line);
                }

                if (groups.size < 2 || groups.size > 12) return bad;

                const parts = Array.from(groups.values(), (compLines, id) => {
                    const lineSet = new Set(compLines);
                    return {
                        id,
                        lines: lineSet,
                        src: lines.map((text, idx) => (lineSet.has(idx + 1) ? text : '')).join('\n')
                    };
                });

                return {
                    ok: true,
                    lines: new Set(stmts.map(s => s.line)),
                    cache: new Map(),
                    verified: undefined,
                    parts
                };
            };

            const ev = (src, opt) => JSON.parse(wasm_bindgen.evaluateReport(src, JSON.stringify(opt)));

            // Selective recomputation: each independent arithmetic component runs alone (other lines blanked,
            // line numbers preserved) and results are cached. Verified once against the full engine; any doubt
            // falls back to full evaluation. Assumes overrides sit in options.inputs keyed by 1-based line.
            const plan = self.labPlan || (self.labPlan = planLab(source));
            const results = data.batch.map(options => {
                const o = { ...defaults, ...options };
                const inputs = o.inputs || {};
                const bad =
                    !plan.ok ||
                    o.mode !== 'correlated' ||
                    o.histograms ||
                    typeof inputs !== 'object' ||
                    Array.isArray(inputs) ||
                    Object.keys(inputs).some(
                        k => !/^[1-9][0-9]*$/.test(k) || !plan.lines.has(Number(k)) || !Number.isFinite(inputs[k])
                    );

                if (bad || plan.verified === false) return ev(source, o);

                const base = JSON.stringify({ ...o, inputs: null });
                const merged = [];
                for (const p of plan.parts) {
                    const own = {};
                    for (const l of p.lines) {
                        const keyName = String(l);
                        if (Object.prototype.hasOwnProperty.call(inputs, keyName)) {
                            own[l] = inputs[keyName];
                        }
                    }
                    const key = p.id + '|' + base + '|' + JSON.stringify(own);
                    let rows = plan.verified ? plan.cache.get(key) : undefined;
                    if (!rows) {
                        rows = ev(p.src, { ...o, inputs: own }).filter(r => p.lines.has(r.line));
                        if (plan.cache.size > 256) plan.cache.clear();
                        plan.cache.set(key, rows);
                    }
                    merged.push(...rows);
                }

                merged.sort((a, b) => a.line - b.line);
                if (plan.verified === undefined) {
                    const whole = ev(source, o);
                    plan.verified = JSON.stringify(whole) === JSON.stringify(merged);
                    return whole;
                }
                return merged;
            });
            postMessage({results});
        } catch(err) {postMessage({error:String(err)})}
    };`;
    const workerURL=URL.createObjectURL(new Blob([glue,'\n',workerCode],{type:'text/javascript'}));
    const source=decode64(document.querySelector('#source a[download]').href.split(',')[1]);
    const defaults={mode:run.mode,seed:run.seed,samples:run.samples};
    let worker, pending, timer, playing;
    function stop() {
        clearInterval(playing); clearTimeout(timer);
        if(pending){worker.terminate(); worker=null; pending(false); pending=null;}
    }
    function evaluate(batch, done) {
        stop();
        const init=!worker;
        if(init) worker=new Worker(workerURL);
        pending=done;
        const fail=message=>{
            stop(); status.textContent='Experiment stopped · '+message;
        };
        timer=setTimeout(()=>fail('time limit reached'),15000);
        worker.onerror=e=>fail(e.message || 'Engine unavailable');
        worker.onmessage=({data})=>{
            clearTimeout(timer);
            if(data.error){fail(data.error);return;}
            pending=null;
            done(data.results);
        };
        worker.postMessage(init?{init,wasm,source,defaults,batch}:{batch});
    }
    const motions=Array.from(source.matchAll(/^# @motion:[ \t]*(\w+)[ \t]+(\w+)[ \t]+(\w+)[ \t]*\r?$/gm));
    const motion=motions[0];
    const controls=element('div',undefined,'parameters');
    const values={}, sliders=[];
    const dependent=run.results.filter(r=>!run.inputs.some(input=>input.line===r.line));
    for(const input of run.inputs) {
        const label=element('label',input.name+' · L'+input.line);
        const field=element('input'), slider=element('input');
        const v=input.value;
        const range=input.range || [Math.min(0,2*v),Math.max(2*v,0)||1,(Math.abs(v)||1)/100];
        slider.type='range';field.type='number';field.step='any';
        [slider.min,slider.max,slider.step]=range;
        field.value=slider.value=v;
        field.setAttribute('aria-label',input.name+' value');
        slider.setAttribute('aria-label',input.name+' slider');
        field.min=range[0];field.max=range[1];
        label.append(slider,field,element('small',input.unit||''));
        controls.append(label);
        values[input.line]=v;
        sliders.push({input,slider,field,range});
        slider.oninput=()=>{ field.value=slider.value; change(input,+field.value) };
        field.onchange=()=>{
            if(!Number.isFinite(field.valueAsNumber)) {field.value=values[input.line];return}
            if(field.valueAsNumber<range[0]||field.valueAsNumber>range[1]){
                field.value=values[input.line];status.textContent='Choose a value between '+range[0]+' and '+range[1]+'.';return;
            }
            slider.value=field.value;
            change(input,field.valueAsNumber);
        };
    }
    const output=element('div',undefined,'live-output');
    const visual=element('div',undefined,'live-plots');
    const analysis=element('div',undefined,'study');
    const options=element('div',undefined,'plot-actions');
    const variable=element('select'), target=element('select');
    variable.setAttribute('aria-label','Vary input');target.setAttribute('aria-label','Track result');
    for(const input of run.inputs) variable.add(new Option(input.name,input.line));
    for(const r of run.results) target.add(new Option(r.name+' · L'+r.line,r.line));
    target.selectedIndex=target.length-1;
    variable.onchange=target.onchange=()=>{stop();analysis.replaceChildren();recalculate()};
    // Pin a computed row, never the rounded DOM values. Imported files contain only inputs.
    let pinned, live;
    const scenarios=element('div',undefined,'scenario-tools');
    const summary=element('div',undefined,'scenario-summary');
    const pin=action('Pin scenario',()=>{
        if(!live)return;
        pinned={inputs:{...values},row:live};
        restore.hidden=clear.hidden=false;
        pin.textContent='Replace pin';
        compare();
    });
    function apply(inputs) {
        for(const {input,slider,field} of sliders){
            values[input.line]=inputs[input.line];
            slider.value=field.value=inputs[input.line];
        }
        analysis.replaceChildren();
        invalidate();
        recalculate();
    }
    function compare(){
        summary.replaceChildren();
        if(!pinned || !live)return;
        const changed=sliders.filter(({input})=>values[input.line]!==pinned.inputs[input.line]);
        const title=changed.length ? changed.map(({input})=>input.name+' '+digits(pinned.inputs[input.line])+
            ' → '+digits(values[input.line])+' '+(input.unit||'')).join('   ·   ') : 'Inputs match the pinned scenario';
        const detail=panel('Pinned → current   ·   '+title,true);
        const table=element('table');
        const head=table.createTHead().insertRow();
        for(const name of ['Result','Pinned','Current','Change'])head.append(element('th',name));
        const body=table.createTBody();
        for(const r of live){
            if(!Number.isFinite(r.value))continue;
            const ref=pinned.row.find(v=>v.line===r.line);
            const delta=ref?.unit===r.unit ? r.value-ref.value : NaN;
            const line=body.insertRow();
            line.append(element('th',r.name+' · L'+r.line));
            line.insertCell().textContent=ref?.text||'—';
            line.insertCell().textContent=r.text;
            line.insertCell().textContent=Number.isFinite(delta) ? (delta>0?'+':'')+digits(delta)+' '+r.unit : '—';
        }
        detail.append(table);
        summary.append(detail);
    }
    const restore=action('Restore pin',()=>apply(pinned.inputs));
    const clear=action('Clear pin',()=>{
        pinned=null;
        restore.hidden=clear.hidden=true;
        pin.textContent='Pin scenario';
        compare();
    });
    restore.hidden=clear.hidden=true;
    const identity=JSON.stringify([run.sha256,run.version,run.catalog,run.settings,defaults]);
    const download=action('Save inputs',()=>save('scenario.json','application/json',
        JSON.stringify({identity,inputs:values},null,2)));
    const file=element('input');
    file.type='file';file.accept='.json';file.hidden=true;
    file.onchange=async()=>{
        const chosen=file.files[0];
        if(!chosen)return;
        file.value='';
        try{
            if(chosen.size>1048576)throw Error();
            const data=JSON.parse(await chosen.text());
            const valid=data.identity===identity && data.inputs && !Array.isArray(data.inputs) &&
                Object.keys(data.inputs).length===sliders.length && sliders.every(({input,range})=>{
                    const n=data.inputs[input.line];
                    return Number.isFinite(n) && n>=range[0] && n<=range[1];
                });
            if(!valid)throw Error();
            apply(data.inputs);
        }catch{
            status.textContent='Cannot load this scenario. Choose a JSON file saved by this report with valid input ranges.';
        }
    };
    scenarios.append(pin,restore,clear,download,action('Load inputs',()=>file.click()),file);
    function invalidate(){
        live=null;
        pin.disabled=download.disabled=true;
        summary.replaceChildren();
    }
    let debounce;
    function change(input,value) {
        values[input.line]=value;
        invalidate();
        stop();clearTimeout(debounce);
        // Keep the action row still when a number field commits on pointer down.
        if(output.childElementCount) output.style.minHeight=output.offsetHeight+'px';
        output.replaceChildren();visual.replaceChildren();analysis.replaceChildren();
        status.textContent='Recalculating…';
        debounce=setTimeout(recalculate,160);
    }
    function render(batch) {
        output.style.minHeight="";
        output.replaceChildren();visual.replaceChildren();
        if(!batch){invalidate();return;}
        live=batch[0];
        pin.disabled=download.disabled=false;
        compare();
        for(const r of batch[0]) {
            if(r.plot) {
                const frame=element('iframe');
                frame.title=r.name; frame.setAttribute('sandbox','allow-scripts');
                const html=/^\s*<(?:!doctype|html)/i.test(r.plot);
                frame.srcdoc=html?r.plot:'<style>body{margin:0;display:grid;place-items:center;min-height:100vh}svg{max-width:100%;height:auto}</style>'+r.plot;
                visual.append(frame);
            } else if(r.value !== undefined && (!dependent.length || dependent.some(v=>v.line===r.line))) {
                const cell=element('div');
                cell.append(element('small',r.name),element('b',r.text));
                output.append(cell);
            }
        }
        status.textContent='Live values · embedded catalog · the numbered results below are the saved run.';
    }
    function recalculate() {
        clearTimeout(debounce);
        evaluate([{inputs:values,charts:true}],render);
    }
    // One clock drives every marker and readout. Pausing, stepping and scrubbing
    // never change the model until the user explicitly applies a frame.
    function timeline(label,input,xs,draw){
        const bar=element('div',undefined,'playback');
        const scrub=element('input'),speed=element('select');
        scrub.type='range';scrub.min=0;scrub.max=xs.length-1;scrub.step=1;
        scrub.setAttribute('aria-label',label);
        speed.setAttribute('aria-label','Playback speed');
        for(const n of [.25,.5,1,2,4])speed.add(new Option(n+'×',n));
        speed.value='1';
        function show(i) {
            scrub.value=i;
            draw(i);
        }
        function pause(){
            clearInterval(playing);
            play.textContent='Play';
        }
        function start(){
            pause();
            play.textContent='Pause';
            playing=setInterval(()=>show((+scrub.value+1)%xs.length),120/+speed.value);
        }
        const play=action('Play',()=>play.textContent==='Pause'?pause():start());
        const step=n=>{pause();show(Math.max(0,Math.min(xs.length-1,+scrub.value+n)));};
        speed.onchange=()=>{if(play.textContent==='Pause')start();};
        scrub.oninput=()=>step(0);
        bar.append(play,action('Back one',()=>step(-1)),action('Step',()=>step(1)),scrub,speed,
            action('Apply frame',()=>apply({...values,[input.line]:xs[+scrub.value]})));
        analysis.append(bar);
        show(0);
    }
    function motionPlot(rows,xs,input,model){
        const paths=motions.map(m=>rows.map(row=>m.slice(2).map(name=>row.find(r=>r.name===name))));
        const unit=paths[0][0][0]?.unit;
        if(!paths.every(path=>path.every(pair=>pair.every(v=>v && Number.isFinite(v.value) && v.unit===unit)))){
            status.textContent='Motion needs finite coordinates in the same unit.';return;
        }
        const all=paths.flat(), vx=all.map(p=>p[0].value),vy=all.map(p=>p[1].value);
        const xmin=Math.min(...vx),ymin=Math.min(...vy);
        const dx=Math.max(...vx)-xmin,dy=Math.max(...vy)-ymin;
        const scale=dx || dy ? Math.min(500/dx,200/dy) : 1;
        const svg=graphic('svg',{viewBox:'0 0 640 280',role:'img','aria-label':'Motion paths'});
        const label=(x,y,value,anchor='middle')=>{
            const text=graphic('text',{x,y,'text-anchor':anchor,'font-size':12,fill:'#344e60'});
            text.textContent=value;
            svg.append(text);
        };
        for(let i=0;i<=4;i++) {
            const x=88+i*125, y=226-i*50;
            svg.append(graphic('path',{d:'M'+x+' 26V226M88 '+y+'H588',stroke:'#dae5ea',fill:'none'}));
            label(x,245,+((xmin+i*125/scale).toPrecision(5)));
            label(78,y+4,+((ymin+i*50/scale).toPrecision(5)),'end');
        }
        label(88,14,(paths.length===1?motion[3]:'y')+' ('+unit+')','start');
        label(338,267,(paths.length===1?motion[2]:'x')+' ('+unit+')');
        const out=element('output'),rate=element('div',undefined,'rate');
        const shapes=paths.map((path,k)=>{
            const color=['#006e66','#a33e11','#5543a6','#2264a1'][k%4];
            const points=path.map(([x,y])=>[88+(x.value-xmin)*scale,226-(y.value-ymin)*scale]);
            const trail=graphic('polyline',{fill:'none',stroke:color,'stroke-width':3});
            const dot=graphic('circle',{r:5,fill:color});
            const arrow=graphic('path',{stroke:color,'stroke-width':2,fill:'none'});
            svg.append(graphic('polyline',{points:points.join(' '),fill:'none',stroke:color,opacity:.45,
                'stroke-width':2,'stroke-dasharray':'5 4'}),trail,dot,arrow);
            // Centered first difference, with one-sided estimates at the ends.
            const rates=path.map((pair,i)=>{
                const a=Math.max(0,i-1), b=Math.min(path.length-1,i+1);
                return pair.map((v,j)=>(path[b][j].value-path[a][j].value)/(xs[b]-xs[a]));
            });
            const legend=element('div');
            legend.style.color=color;
            rate.append(legend);
            return {points,trail,dot,arrow,rates,legend};
        });
        const peak=Math.max(...shapes.flatMap(s=>s.rates.map(v=>Math.hypot(...v))));
        const velocity=input.unit==='s' && unit==='m';
        status.textContent='Equal axis scale · arrows show estimated '+(velocity?'velocity':'change per '+motion[1])+' · playback time is illustrative.';
        analysis.append(out,svg,rate);
        const tracked=rows.map(row=>row.find(r=>r.line===model.line));
        const values=tracked.map(r=>r?.value);
        const marker=graphic('circle',{r:5,fill:'#a33e11'});
        const caption=element('div');
        const trace=graphic('svg',{viewBox:'0 0 640 88',class:'track',role:'img','aria-label':model.name+' vs '+input.name});
        const lo=Math.min(...values),hi=Math.max(...values);
        const x=i=>24+592*i/(xs.length-1), y=i=>hi===lo?44:76-64*(values[i]-lo)/(hi-lo);
        if(tracked.every(r=>Number.isFinite(r?.value)&&r.unit===model.unit)){
            trace.append(graphic('polyline',{points:values.map((v,i)=>[x(i),y(i)]).join(' '),stroke:'#2264a1',fill:'none','stroke-width':2}),marker);
            analysis.append(caption,trace);
        }
        timeline('Motion frame',input,xs,i=>{
            out.textContent=motion[1]+' = '+digits(xs[i])+' '+(input.unit||'')+'   ·   '+
                paths.map(path=>path[i].map(r=>r.name+' = '+digits(r.value)+' '+r.unit).join('   ·   ')).join('   /   ');
            if(trace.isConnected){
                caption.textContent=model.name+' = '+tracked[i].text+'   ·   '+(hi===lo?'Constant':digits(lo)+' … '+digits(hi)+' '+model.unit);
                marker.setAttribute('cx',x(i));marker.setAttribute('cy',y(i));
            }
            shapes.forEach(({points,trail,dot,arrow,rates,legend},k)=>{
                const [px,py]=points[i], [u,v]=rates[i];
                trail.setAttribute('points',points.slice(0,i+1).join(' '));
                dot.setAttribute('cx',px);dot.setAttribute('cy',py);
                const length=peak ? 24*Math.hypot(u,v)/peak : 0;
                arrow.setAttribute('transform','translate('+px+' '+py+') rotate('+(-Math.atan2(v,u)*180/Math.PI)+')');
                arrow.setAttribute('d',length>4?'M0 0H'+length+'m-4 -3l4 3 -4 3':'');
                legend.textContent=motions[k].slice(2).join(', ')+'   ·   '+(velocity?'v':'rate')+
                    ' ≈ ('+digits(u)+', '+digits(v)+') '+(unit||'1')+' / '+(input.unit||input.name);
            });
        });
    }
    function study(kind, refreshed=false) {
        clearTimeout(debounce);
        // A study may be requested before the last input change has rendered.
        if(!refreshed && !output.childElementCount) {
            evaluate([{inputs:values,charts:true}],rows=>{
                if(rows){render(rows);study(kind,true);}
            });
            return;
        }
        const input=kind==='motion' ? sliders.find(s=>s.input.name===motion[1]) : sliders[variable.selectedIndex];
        const index=input.input.line;

        const model=run.results[target.selectedIndex];
        const batch=[], xs=[];
        const add=(line,value)=>batch.push({inputs:{...values,[line]:value}});
        if(kind==='sensitivity') {
            for(const {input,range} of sliders) {
                const v=values[input.line], h=Math.abs(v)*.001 || range[2];
                xs.push(h);add(input.line,v-h);add(input.line,v+h);
            }
        } else if(kind==='distribution') {
            // Request the empirical draws from the engine for this scenario.
            batch.push({inputs:values,mode:'monte_carlo',samples:2000,distribution:true});
        } else {
            for(let i=0;i<=40;i++) {
                const x=input.range[0]+(input.range[1]-input.range[0])*i/40;
                xs.push(x);add(index,x);
            }
        }
        status.textContent='Evaluating '+batch.length+' scenario(s)…';
        analysis.replaceChildren();
        evaluate(batch,rows=>{
            if(!rows)return;
            if(kind==='motion')return motionPlot(rows,xs,input.input,model);
            const series=rows.map(row=>row.find(r=>r.line===model.line));
            if(series.some(r=>!r || !Number.isFinite(r.value) || r.unit!==model.unit)){
                status.textContent='This output changed unit or was unavailable. Choose another result.';return;
            }
            status.textContent='Exploring '+model.name+' · all other controls held at their current values.';
            if(kind==='distribution'){
                const r=series[0];
                analysis.append(r.distribution ? histogram(r.distribution) :
                    element('p','No sampled distribution for this result. Choose a result with measured inputs.'));
                return;
            }
            if(kind==='sensitivity'){
                const changes=sliders.map(({input},i)=>{
                    const delta=(series[2*i+1].value-series[2*i].value)/2;
                    return {name:input.name,h:xs[i],delta,slope:delta/xs[i],unit:input.unit||'1'};
                }).sort((a,b)=>Math.abs(b.delta)-Math.abs(a.delta));
                analysis.append(element('p','Local response · central differences at ±0.1% of each input, or one slider step at zero. Ranked by absolute response.'));
                for(const c of changes) analysis.append(element('div',c.name+'   ±'+digits(c.h)+' '+c.unit+'   →   '+digits(c.delta)+' '+model.unit+'   ·   slope '+digits(c.slope)+' ('+model.unit+')/('+c.unit+')'));
                return;
            }
            const ys=series.map(r=>r.value), lo=Math.min(...ys), hi=Math.max(...ys);
            const svg=graphic('svg',{viewBox:'0 0 640 220',role:'img','aria-label':model.name+' vs '+input.input.name});
            const y=v=>hi===lo ? 110 : 185-150*(v-lo)/(hi-lo);
            const points=ys.map((v,i)=>(85+13*i)+','+y(v));
            svg.append(graphic('path',{d:'M85 22V185H605',fill:'none',stroke:'#91a5b3'}),
                graphic('polyline',{points:points.join(' '),fill:'none',stroke:'#00786c','stroke-width':2.5}));
            const marker=graphic('circle',{r:6,fill:'#bc5620'});
            svg.append(marker);
            for(const [x,py,v] of [[55,38,hi],[55,185,lo],[85,207,xs[0]],[605,207,xs[40]]]){
                const text=graphic('text',{x,y:py,'text-anchor':'middle','font-size':12});
                text.textContent=digits(v);svg.append(text);
            }
            const readout=element('output');
            analysis.append(readout,svg);
            timeline('Animation frame',input.input,xs,i=>{
                marker.setAttribute('cx',85+13*i);marker.setAttribute('cy',y(ys[i]));
                readout.textContent=input.input.name+' = '+digits(xs[i])+' '+(input.input.unit||'')+'   →   '+model.name+' = '+digits(ys[i])+' '+model.unit;
            });
            const extrema=element('div',undefined,'extrema');
            extrema.append(element('span',lo===hi?'Constant across all samples':'Sampled extrema · first of any ties'));
            if(lo!==hi)for(const [name,v] of [['min',lo],['max',hi]]){
                const x=xs[ys.indexOf(v)];
                extrema.append(action('Apply '+name+' · '+digits(v)+' '+model.unit+' at '+digits(x)+' '+(input.input.unit||''),
                    ()=>apply({...values,[index]:x})));
            }
            const csv=action('CSV',()=>save('sweep.csv','text/csv',[csvHeader(input.input.name)+','+csvHeader(model.name),
                ...xs.map((v,i)=>v+','+ys[i])].join('\r\n')));
            extrema.append(csv);analysis.append(extrema);
        });
    }
    const reset=action('Reset inputs',()=>apply(Object.fromEntries(run.inputs.map(i=>[i.line,i.value]))));
    options.append(reset,element('span','Vary'),variable,element('span','Track'),target,
        action('Sweep',()=>study('sweep')),action('Sensitivity',()=>study('sensitivity')),
        action('Monte Carlo',()=>study('distribution')));
    if(motion && sliders.some(s=>s.input.name===motion[1]) &&
       motions.every(m=>m[1]===motion[1] && m.slice(1).every(name=>run.results.filter(r=>r.name===name).length===1))) {
        options.append(action('Motion',()=>study('motion')));
    }
    evaluate([{inputs:{},charts:true}],batch=>{
        if(!batch)return;
        const equal=(x,y)=>Number.isFinite(x)&&Number.isFinite(y)&&Math.abs(x-y)<=1e-10*Math.max(1e-20,Math.abs(x),Math.abs(y));
        for(const r of run.results){
            const check=batch[0].find(v=>v.line===r.line);
            if(!check || check.unit!==r.unit || !equal(check.value,r.value) || !equal(check.uncertainty,r.u)){
                status.textContent='Browser baseline differs at L'+r.line+'. Controls disabled. Use the saved run below.';return;
            }
        }
        lab.append(controls,scenarios,output,options,analysis,summary,visual);
        render(batch);
    });
}
startLab().catch(e=>document.querySelector('#lab .status').textContent='Browser experiment unavailable · '+e.message);
