// The native field serializer stores (x, y, u, v) with y varying fastest.
(() => {
    for(const source of document.querySelectorAll('.fig-frame svg[data-field]')) {
        const rows=source.dataset.field.split(' ').map(row=>row.split(',').map(Number));
        const n=Math.sqrt(rows.length);
        if(!Number.isInteger(n)||n<2||rows.some(r=>r.length!==4||!r.every(Number.isFinite)))continue;
        const dx=rows[n][0]-rows[0][0],dy=rows[1][1]-rows[0][1];
        if(!(dx>0&&dy>0)||rows.some(([x,y],k)=>
            Math.abs((x-rows[0][0])/dx-Math.floor(k/n))>1e-7||
            Math.abs((y-rows[0][1])/dy-k%n)>1e-7))continue;
        const panelNode=panel('Particles, divergence and curl');
        panelNode.classList.add('inspect');
        source.closest('figure').append(panelNode);
        panelNode.ontoggle=()=>{
            if(!panelNode.open)return;
            setup(panelNode,rows,n,dx,dy);
        };
    }
    function setup(box,rows,n,dx,dy) {
        const last=n-1, at=(i,j)=>rows[i*n+j];
        const data=rows.map(([x,y,u,v],k)=>{
            const i=Math.floor(k/n),j=k%n;
            const a=at(Math.max(0,i-1),j), b=at(Math.min(last,i+1),j);
            const c=at(i,Math.max(0,j-1)), d=at(i,Math.min(last,j+1));
            const gx=t=>(b[t]-a[t])/(b[0]-a[0]), gy=t=>(d[t]-c[t])/(d[1]-c[1]);
            return [x,y,u,v,Math.hypot(u,v),gx(2)+gy(3),gx(3)-gy(2)];
        });
        if(!data.every(row=>row.every(Number.isFinite))) {
            box.ontoggle=null;
            box.append(element('p','Field derivatives exceed the numeric range.'));
            return;
        }
        const bar=element('div',undefined,'plot-actions'), metric=element('select');
        metric.setAttribute('aria-label','Field quantity');
        ['Magnitude','Divergence','Curl z'].forEach((s,i)=>metric.add(new Option(s,4+i)));
        const chart=graphic('svg',{viewBox:'0 0 440 440',role:'img','aria-label':'Sampled field and particle paths'});
        chart.style.maxWidth='520px';
        const cell=400/n, px=i=>20+cell*(i+.5), py=j=>px(last-j);
        const tiles=data.map((_,k)=>{
            const tile=graphic('rect',{x:px(Math.floor(k/n))-cell/2,y:py(k%n)-cell/2,width:cell+.15,height:cell+.15});
            tile.onclick=()=>inspect(k);
            chart.append(tile);
            return tile;
        });
        const colorbar=element('div'), legend=element('div');
        legend.style.cssText='display:flex;justify-content:space-between;font: .84rem var(--mono)';
        colorbar.style.height='9px';
        const selector=element('input'),out=element('output');
        selector.type='range';selector.min=0;selector.max=data.length-1;selector.value=0;
        selector.setAttribute('aria-label','Inspect field sample');
        const focus=graphic('rect',{width:cell-2,height:cell-2,fill:'none',stroke:'#ffbe47','stroke-width':2,'pointer-events':'none'});
        function inspect(k) {
            selector.value=k;
            focus.setAttribute('x',px(Math.floor(k/n))-cell/2+1);
            focus.setAttribute('y',py(k%n)-cell/2+1);
            out.textContent=data[k].map((v,i)=>['x','y','u','v','Magnitude','Divergence','Curl z'][i]+' '+digits(v)).join(' · ');
        }
        function paint() {
            const k=+metric.value;
            const scale=data.reduce((m,r)=>Math.max(m,Math.abs(r[k])),0);
            const color=q=>'hsl('+(q<0?212:172)+',68%,'+(13+Math.abs(q)*31)+'%)';
            tiles.forEach((tile,i)=>tile.setAttribute('fill',color(scale?data[i][k]/scale:0)));
            colorbar.style.background=scale?'linear-gradient(to right,'+(k===4?'':color(-1)+',')+color(0)+','+color(1)+')':color(0);
            legend.replaceChildren(element('span',digits(k===4?0:-scale)),element('span',metric.selectedOptions[0].text),element('span',digits(scale)));
        }
        selector.oninput=()=>inspect(+selector.value);
        metric.onchange=paint;
        chart.append(focus);
        inspect(0);paint();
        // Bilinear interpolation plus midpoint integration, in grid coordinates.
        // Normalize the clock globally to preserve velocity ratios.
        const speed=data.reduce((m,r)=>Math.max(m,Math.hypot(r[2]/dx,r[3]/dy)),0);
        const inside=([x,y])=>x>=0&&x<=last&&y>=0&&y<=last;
        function step([x,y],dt) {
            const i=Math.min(last-1,Math.floor(x)), j=Math.min(last-1,Math.floor(y));
            const a=x-i,b=y-j;
            const f=k=>(1-a)*((1-b)*at(i,j)[k]+b*at(i,j+1)[k])+a*((1-b)*at(i+1,j)[k]+b*at(i+1,j+1)[k]);
            return [dt*(f(2)/dx/speed),dt*(f(3)/dy/speed)];
        }
        const particles=Array.from({length:49},(_,k)=>{
            const start=[last*(k%7+.5)/7,last*(Math.floor(k/7)+.5)/7];
            const trail=graphic('polyline',{fill:'none',stroke:'#ffffff88','stroke-width':1.6,'pointer-events':'none'});
            const dot=graphic('circle',{r:3,fill:'#fff','pointer-events':'none'});
            chart.append(trail,dot);
            return {start,dot,trail,history:[]};
        });
        function move(dt=0) {
            for(const p of particles) {
                let next=p.start;
                if(dt&&speed) {
                    const [u,v]=step(p.pos,dt/2);
                    const mid=[p.pos[0]+u,p.pos[1]+v];
                    if(inside(mid)) {
                        const [s,t]=step(mid,dt);
                        const end=[p.pos[0]+s,p.pos[1]+t];
                        if(inside(end))next=end;
                    }
                }
                if(next===p.start)p.history.length=0;
                p.pos=next;
                const x=px(next[0]),y=py(next[1]);
                p.dot.setAttribute('cx',x);p.dot.setAttribute('cy',y);
                p.history.push(x+','+y);
                if(p.history.length>24)p.history.shift();
                p.trail.setAttribute('points',p.history.join(' '));
            }
        }
        let frame=null,prev;
        function tick(time) {
            if(!box.open||document.hidden)return pause();
            move(Math.min(.12,(time-prev)*.003));
            prev=time;
            frame=requestAnimationFrame(tick);
        }
        function pause() {
            cancelAnimationFrame(frame);frame=null;
            play.textContent='Play particles';
        }
        const play=action('Play particles',()=>{
            if(frame!==null)return pause();
            prev=performance.now();
            play.textContent='Pause particles';
            frame=requestAnimationFrame(tick);
        });
        play.disabled=!speed;
        box.ontoggle=pause;
        document.addEventListener('visibilitychange',pause);
        move();
        bar.append(metric,play,action('Reset particles',()=>{pause();move()}),
            action('Field CSV',()=>save(box.closest('figure').id+'-field.csv','text/csv',
                ['x,y,u,v,magnitude,divergence,curl_z',...data].join('\r\n'))),out);
        box.append(bar,selector,chart,colorbar,legend,
            element('p','Select a cell or move the slider. Divergence = ∂u/∂x + ∂v/∂y. Curl z = ∂v/∂x − ∂u/∂y. Centered differences use one-sided estimates at edges.'),
            element('small','Derived from sampled values. The field generator substitutes zero where evaluation fails. Particles follow interpolated velocities on a relative clock and restart at the boundary.'));
    }
})();
