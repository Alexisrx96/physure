// Optional offline analysis. Measurements in the saved figures remain unchanged.
(() => {
    const ink = '#163248', teal = '#006e66', rust = '#b74b16', blue = '#3155b4';
    const line = (svg, points, stroke, attrs={}) => svg.append(graphic('polyline', {
        points:points.join(' '), fill:'none', stroke, 'stroke-width':2, ...attrs
    }));
    function label(svg,x,y,text,anchor='middle') {
        const node=graphic('text',{x,y,fill:ink,'font-size':12,'text-anchor':anchor});
        node.textContent=text;
        svg.append(node);
    }
    function sheet(w,h,name) {
        return graphic('svg',{viewBox:'0 0 '+w+' '+h, role:'img','aria-label':name,
            style:'font-family:system-ui,sans-serif;background:#fff'});
    }
    function extent(values) {
        let low=Infinity, high=-Infinity;
        for(const n of values){low=Math.min(low,n);high=Math.max(high,n)}
        return [low,high];
    }
    const mean = xs=>xs.reduce((a,v)=>a+v,0)/xs.length;
    const dot = (xs,ys)=>xs.reduce((sum,x,i)=>sum+x*ys[i],0);
    function normalize(xs) {
        const [lo,hi]=extent(xs);
        return v=>hi===lo ? 0.5 : (v-lo)/(hi-lo);
    }
    function picker(bar,name,items) {
        const select=element('select'), wrap=element('label',name+' ');
        items.forEach((s,i)=>select.add(new Option(s,i)));
        wrap.append(select);
        bar.append(wrap);
        return select;
    }
    function toggle(bar,name) {
        const box=element('input'), wrap=element('label');
        box.type='checkbox';
        wrap.append(box,' '+name);
        bar.append(wrap);
        return box;
    }
    function png(source,id) {
        const button=action('PNG',async()=>{
            button.disabled=true;
            try {
                const copy=source.cloneNode(true);
                copy.querySelector('.crosshair')?.remove();
                copy.removeAttribute('data-points');
                copy.querySelectorAll('.sample').forEach(s=>s.style.removeProperty('display'));
                if(copy.classList.contains('curve')) copy.setAttribute('viewBox','0 0 600 350');
                const {width,height}=copy.viewBox.baseVal;
                const scale=Math.min(4,8192/width,8192/height,Math.sqrt(16000000/(width*height)));
                const canvas=element('canvas');
                canvas.width=Math.round(width*scale);
                canvas.height=Math.round(height*scale);
                copy.setAttribute('width',canvas.width);
                copy.setAttribute('height',canvas.height);
                const image=new Image();
                image.src='data:image/svg+xml;charset=utf-8,'+encodeURIComponent(new XMLSerializer().serializeToString(copy));
                await image.decode();
                const context=canvas.getContext('2d');
                context.fillStyle='#fff';
                context.fillRect(0,0,canvas.width,canvas.height);
                context.drawImage(image,0,0);
                const data=await new Promise(resolve=>canvas.toBlob(resolve));
                if(!data) throw new Error();
                save(id+'.png','image/png',data);
            } catch {
                button.textContent='PNG unavailable';
            } finally {
                button.disabled=false;
            }
        });
        button.title='High-resolution PNG · up to 4×';
        return button;
    }

    // Center before fitting to avoid subtracting large, nearly equal raw moments.
    function fit(rows) {
        const x=rows.map(p=>p[0]), y=rows.map(p=>p[1]);
        const mx=mean(x), my=mean(y), dx=x.map(v=>v-mx), dy=y.map(v=>v-my);
        const xx=dot(dx,dx), yy=dot(dy,dy);
        if(!xx || x.every(v=>v===x[0])) return null;
        const slope=dot(dx,dy)/xx;
        const predict=v=>my+slope*(v-mx);
        const residuals=x.map((v,i)=>y[i]-predict(v));
        const error=dot(residuals,residuals);
        return {slope,predict,residuals,rmse:Math.sqrt(error/x.length),r2:yy&&!y.every(v=>v===y[0])?1-error/yy:null};
    }
    function curvePanel(figure,svg,curves) {
        const d=panel('Curve analysis'), bar=element('div',undefined,'plot-actions');
        const body=element('div');
        d.classList.add('inspect');
        figure.append(d);
        d.append(bar,body);
        const raw=node=>node.dataset.points.split(' ').map(r=>r.split(',').map(Number));
        const rows=raw(svg);
        const peers=curves.filter(c=>c!==svg && c.dataset.x===svg.dataset.x && c.dataset.y===svg.dataset.y);
        const overlay=peers.length && picker(bar,'Overlay',['None',...peers.map(c=>c.closest('figure').querySelector('figcaption span').textContent)]);
        const logX=toggle(bar,'Log x'), logY=toggle(bar,'Log y');
        const mode=picker(bar,'View',['Slope and area','Linear fit','Residuals']);
        const cursor=element('input');
        cursor.type='range';cursor.min=0;cursor.max=rows.length-1;
        cursor.value=Math.floor(rows.length/2);
        cursor.setAttribute('aria-label','Local slope sample');
        d.append(cursor);
        const model=fit(rows);
        function draw() {
            if(!d.open)return;
            body.replaceChildren();
            const slope=mode.value==='0', residual=mode.value==='2';
            cursor.hidden=!slope;
            logY.disabled=residual;
            if(overlay)overlay.disabled=residual;
            const a=rows.map(p=>p[0]), b=rows.map(p=>p[1]);
            const compare=!residual && overlay && +overlay.value?raw(peers[+overlay.value-1]):[];
            const series=residual&&model?a.map((x,i)=>[x,model.residuals[i]]):rows;
            const lx=logX.checked, ly=!residual&&logY.checked;
            const warn=text=>body.append(element('p',text));
            if(!slope && (!model || !Number.isFinite(model.rmse)))return warn('Fit unavailable. Check for distinct x values and finite data.');
            const all=series.concat(compare);
            if(all.some(([x,y])=>lx&&x<=0||ly&&y<=0))return warn('Log axes require strictly positive values. No points were dropped.');
            const tx=lx?Math.log10:v=>v, ty=ly?Math.log10:v=>v;
            const vx=all.map(p=>tx(p[0])), vy=all.map(p=>ty(p[1]));
            if(!ly&&(slope||residual))vy.push(0);
            const [xmin,xmax]=extent(vx),[ymin,ymax]=extent(vy);
            const fx=normalize(vx),fy=normalize(vy);
            const x=v=>92+490*fx(tx(v)), y=v=>216-178*fy(ty(v));
            const chart=sheet(640,276,'Analysis of '+svg.dataset.y+' by '+svg.dataset.x);
            const fmt=n=>String(+n.toPrecision(4));
            for(let i=0;i<=4;i++) {
                const u=92+i*122.5, v=216-i*44.5;
                const xt=xmin+(xmax-xmin)*i/4, yt=ymin+(ymax-ymin)*i/4;
                chart.append(graphic('path',{d:'M'+u+' 38V216M92 '+v+'H582',stroke:'#dbe5ea'}));
                if(xmin!==xmax||i===2)label(chart,u,235,fmt(lx?10**xt:xt));
                if(ymin!==ymax||i===2)label(chart,83,v+4,fmt(ly?10**yt:yt),'end');
            }
            const xlabel=svg.dataset.x, ylabel=svg.dataset.y;
            label(chart,337,261,xlabel+(lx?' · log₁₀':''));
            label(chart,92,22,(residual?'Residual · ':'')+ylabel+(ly?' · log₁₀':''),'start');
            const pts=data=>data.map(([u,v])=>[x(u),y(v)]);
            const main=pts(series);
            if(compare.length)line(chart,pts(compare),blue,{'stroke-dasharray':'6 4'});
            body.append(chart);
            if(slope) {
                const i=+cursor.value;
                const area=rows.slice(1).reduce((sum,[u,v],k)=>sum+(u-a[k])*(v+b[k])/2,0);
                const left=Math.max(0,i-1),right=Math.min(a.length-1,i+1);
                const secant=(k,j)=>(b[j]-b[k])/(a[j]-a[k]);
                const derivative=i===left||i===right?secant(left,right):
                    ((a[right]-a[i])*secant(left,i)+(a[i]-a[left])*secant(i,right))/(a[right]-a[left]);
                if(!ly)chart.append(graphic('polygon',{points:[[x(a[0]),y(0)],...main,[x(a.at(-1)),y(0)]].join(' '),fill:'#00776e22'}));
                const neighbors=[a[left],a[right]];
                if(Number.isFinite(derivative)&&!lx&&!ly) {
                    const values=neighbors.map(u=>[u,b[i]+(u-a[i])*derivative]);
                    if(values.every(p=>y(p[1])>=24&&y(p[1])<=220))line(chart,pts(values),rust,{'stroke-dasharray':'5 3'});
                }
                chart.append(graphic('circle',{cx:x(a[i]),cy:y(b[i]),r:6,fill:rust}));
                body.append(facts({['Sample '+(i+1)]:xlabel+' = '+digits(a[i])+' · '+ylabel+' = '+digits(b[i]),
                    'Local slope Δy/Δx':digits(derivative),'Signed area ∫ y dx':digits(area)}));
                warn('Finite differences and trapezoids use original coordinates. Endpoints use one-sided slopes.');
            } else {
                if(residual)line(chart,[[92,y(0)],[582,y(0)]],rust);
                else if(!lx&&!ly) {
                    const ends=[xmin,xmax];
                    if(model.slope)for(const level of [ymin,ymax]) {
                        const at=xmin+(level-model.predict(xmin))/model.slope;
                        if(at>xmin&&at<xmax)ends.push(at);
                    }
                    const bounds=ends.sort((u,v)=>u-v).filter(v=>y(model.predict(v))>=37.99&&y(model.predict(v))<=216.01);
                    line(chart,pts(bounds.map(u=>[u,model.predict(u)])),rust,{'stroke-dasharray':'5 3'});
                }
                body.append(facts({'Slope':digits(model.slope),'Intercept':digits(model.predict(0)),
                    'R²':digits(model.r2),'RMSE':digits(model.rmse)}));
                if(model.residuals.length>=5) {
                    const median=list=>{
                        const ordered=[...list].sort((a,b)=>a-b), n=ordered.length;
                        return (ordered[Math.floor(n/2)]+ordered[Math.floor((n-1)/2)])/2;
                    };
                    const center=median(model.residuals), deviations=model.residuals.map(r=>Math.abs(r-center));
                    const mad=median(deviations);
                    const flags=deviations.flatMap((v,i)=>.67448975*v>3.5*mad?[i]:[]);
                    if(mad>Number.EPSILON*Math.max(...b.slice(0,500).map(Math.abs))*16) {
                        warn('Residuals beyond 3.5 robust standard deviations (MAD) · '+(flags.length?flags.slice(0,20).map(i=>'#'+(i+1)).join(', ')+(flags.length>20?' …':''):'none')+'. All samples remain in the fit.');
                        for(const i of flags.slice(0,400))chart.append(graphic('circle',{cx:main[i][0],cy:main[i][1],r:6,fill:'none',stroke:rust,'stroke-width':2}));
                    } else warn('Residual spread too small for a reliable MAD screen.');
                }
                warn('Unweighted least squares on the original series. Residuals are observed minus fitted. Fit line shown on linear axes only.');
                body.append(action('Residual CSV',()=>save(figure.id+'-residuals.csv','text/csv',
                    [[csvHeader(xlabel),csvHeader(ylabel),'fitted','residual'],...a.map((u,i)=>[u,b[i],model.predict(u),model.residuals[i]])].join('\r\n'))));
            }
            if(!residual)line(chart,main,teal);
            if(main.length<=400||residual)chart.append(graphic('path',{d:main.map(([u,v])=>'M'+u+' '+v+'h.01').join(''),stroke:teal,'stroke-width':5,'stroke-linecap':'round'}));
            if(compare.length)warn('Teal shows this figure. Blue dashes show the overlay, excluded from calculations.');
            body.append(png(chart,figure.id+'-analysis'));
        }
        d.ontoggle=bar.onchange=cursor.oninput=draw;
    }

    // Diagonalize the symmetric correlation matrix with Jacobi rotations.
    function principal(rows) {
        const columns=rows[0].map((_,j)=>{
            const column=rows.map(r=>r[j]);
            if(column.every(v=>v===column[0]))return null;
            const average=mean(column);
            const centered=column.map(x=>x-average);
            const sigma=Math.sqrt(dot(centered,centered)/(rows.length-1));
            return sigma>0 ? centered.map(x=>x/sigma) : null;
        }).filter(Boolean);
        const n=columns.length;
        if(n<2)return;
        const a=columns.map(c=>columns.map(d=>dot(c,d)/(rows.length-1)));
        const basis=a.map((row,i)=>row.map((_,j)=>Number(i===j)));
        for(let sweep=0;sweep<40;sweep++) {
            let rotated=false;
            for(let i=0;i<n;i++)for(let j=i+1;j<n;j++) {
                if(Math.abs(a[i][j])<1e-12)continue;
                rotated=true;
                const angle=.5*Math.atan2(2*a[i][j],a[j][j]-a[i][i]);
                const c=Math.cos(angle),s=Math.sin(angle);
                function rotate(row) {
                    const x=row[i],y=row[j];
                    row[i]=c*x-s*y;row[j]=s*x+c*y;
                }
                a.forEach(rotate);
                basis.forEach(rotate);
                for(let k=0;k<n;k++){
                    const x=a[i][k],y=a[j][k];
                    a[i][k]=c*x-s*y;a[j][k]=s*x+c*y;
                }
            }
            if(!rotated)break;
        }
        const order=a.map((_,i)=>i).sort((i,j)=>a[j][j]-a[i][i]).slice(0,2);
        const scores=rows.map((_,k)=>order.map(i=>a[i][i]<1e-14?0:
            columns.reduce((sum,col,j)=>sum+col[k]*basis[j][i],0)));
        if(!scores.every(pair=>pair.every(Number.isFinite)))return;
        return {scores,labels:order.map((i,k)=>'PC'+(k+1)+' · '+(100*Math.max(0,a[i][i])/n).toFixed(2)+'%')};
    }
    // Deterministic farthest-first seeds. Clustering is exploratory, in the displayed PC plane.
    function clusters(points,k) {
        const dist=(a,b)=>(a[0]-b[0])**2+(a[1]-b[1])**2;
        let centers=[points[0]];
        while(centers.length<k) {
            const nearest=p=>Math.min(...centers.map(c=>dist(p,c)));
            const next=points.reduce((a,b)=>nearest(a)>nearest(b)?a:b);
            if(!nearest(next))return null;
            centers.push(next);
        }
        let ids=[];
        for(let iteration=0;iteration<60;iteration++) {
            const sums=centers.map(()=>[0,0,0]);
            let changed=false;
            points.forEach((p,i)=>{
                let best=0;
                for(let j=1;j<k;j++)if(dist(p,centers[j])<dist(p,centers[best]))best=j;
                if(ids[i]!==best)changed=true;
                ids[i]=best;
                sums[best][0]+=p[0];sums[best][1]+=p[1];sums[best][2]++;
            });
            if(!changed)return ids;
            if(sums.some(c=>!c[2]))return null;
            centers=sums.map(([x,y,n])=>[x/n,y/n]);
        }
        return null;
    }
    function dimensions(figure,svg) {
        const d=panel('Principal components and scatterplot matrix');
        d.classList.add('inspect');
        figure.append(d);
        d.ontoggle=()=>{
            if(!d.open||d.children.length>1)return;
            const samples=[...svg.querySelectorAll('.sample')];
            const names=[...svg.querySelectorAll('g[transform] text:first-child')].slice(0,24).map(n=>n.textContent);
            const rows=samples.map(s=>[...s.querySelectorAll('circle')].slice(0,24).map(c=>+c.dataset.value));
            const count=Math.min(6,names.length);
            const bar=element('div',undefined,'plot-actions');
            const mode=picker(bar,'Projection',['Principal components','Scatterplot matrix']);
            const group=picker(bar,'Clusters',['Off','2','3','4','5']);
            const pick=element('input');
            pick.type='range';pick.min=1;pick.max=rows.length;pick.value=1;
            pick.setAttribute('aria-label','Highlight sample');
            const status=element('output'), view=element('div'), info=element('p');
            bar.append(pick,action('Clear highlight',()=>highlight([])),status);
            d.append(bar,view,info);
            let maps=[], chart, layer, ids=[], pca;
            function highlight(selected) {
                ids=selected;
                svg.classList.toggle('brushing',d.open&&!!ids.length);
                const set=new Set(ids);
                samples.forEach((s,i)=>s.classList.toggle('brushed',set.has(i)));
                status.textContent=ids.length?'Highlighted '+ids.length+' · '+ids.slice(0,8).map(i=>'#'+(i+1)).join(', ')+(ids.length>8?' …':''):'Drag across a panel or use the slider to highlight rows.';
                if(layer)layer.setAttribute('d',maps.map(m=>ids.map(i=>'M'+m.x(i)+' '+m.y(i)+'h.01').join('')).join(''));
            }
            function draw() {
                maps=[];view.replaceChildren();
                const matrix=mode.value==='1';
                group.disabled=matrix;
                const size=matrix?100:320, w=matrix?count*size+32:500;
                chart=sheet(w,matrix?w:370,'Standardized principal components or pairwise scatterplots');
                chart.classList.add('brush');
                view.append(chart);
                const stride=Math.ceil(rows.length/1200);
                function scatter(data,i,j,x0,y0,width,height) {
                    const sx=normalize(data.map(row=>row[i])),sy=normalize(data.map(row=>row[j]));
                    const x=k=>x0+6+(width-12)*sx(data[k][i]), y=k=>y0+height-6-(height-12)*sy(data[k][j]);
                    maps.push({x,y,x0,y0,width,height});
                    chart.append(graphic('rect',{x:x0,y:y0,width,height,fill:'#f6fafb',stroke:'#c6d8df'}));
                    let path='';
                    for(let k=0;k<data.length;k+=stride)path+='M'+x(k)+' '+y(k)+'h.01';
                    chart.append(graphic('path',{d:path,stroke:teal,'stroke-linecap':'round','stroke-width':matrix?4:7,opacity:.72}));
                }
                if(matrix) {
                    for(let i=0;i<count;i++){
                        label(chart,32+size*(i+.5),20,i+1);
                        label(chart,15,36+size*(i+.5),i+1);
                        for(let j=0;j<count;j++)scatter(rows,i,j,32+size*i,32+size*j,size-4,size-4);
                    }
                    info.textContent='First '+count+' axes · column x, row y · '+names.slice(0,count).map((s,i)=>(i+1)+' '+s).join(' · ');
                } else {
                    pca ||= principal(rows);
                    if(!pca) {
                        view.replaceChildren();
                        info.textContent='PCA requires two varying dimensions and at least two samples.';
                    } else {
                        scatter(pca.scores,0,1,30,30,440,296);
                        label(chart,250,350,pca.labels[0]);
                        label(chart,30,20,pca.labels[1],'start');
                        info.textContent='Explained variance · first '+names.length+' axes standardized over all rows. Constant columns omitted.';
                        const groups=+group.value?clusters(pca.scores,+group.value+1):null;
                        if(groups){
                            const palette=['#006e66','#b84d00','#3155b4','#933a84','#555'];
                            const map=maps[0];
                            info.append(' K-means on PC1 and PC2 only. Select a group to highlight its samples.');
                            for(let g=0;g<=+group.value;g++){
                                const members=groups.flatMap((v,i)=>v===g?[i]:[]);
                                const path=members.filter(i=>i%stride===0).map(i=>'M'+map.x(i)+' '+map.y(i)+'h.01').join('');
                                chart.append(graphic('path',{d:path,stroke:palette[g],'stroke-width':8,'stroke-linecap':'round'}));
                                const select=action('Group '+(g+1)+' · '+members.length,()=>highlight(members));
                                select.style.background=palette[g];
                                view.append(select);
                            }
                        } else if(+group.value)info.append(' Fewer distinct points than requested groups, or no stable partition.');
                        view.append(action('Scores CSV',()=>save(figure.id+'-scores.csv','text/csv',
                            ['sample,PC1,PC2'+(groups?',group':''),...pca.scores.map((r,i)=>[i+1,...r,...(groups?[groups[i]+1]:[])])].join('\r\n'))));
                    }
                }
                info.append(' All rows participate, including hidden samples.'+(stride>1?' Every '+stride+'th point drawn.':''));
                layer=graphic('path',{stroke:rust,'stroke-width':8,'stroke-linecap':'round'});
                chart.append(layer);
                if(maps.length)view.append(png(chart,figure.id+'-projection'));
                highlight(ids);
                const point=e=>new DOMPoint(e.clientX,e.clientY).matrixTransform(chart.getScreenCTM().inverse());
                let start,map;
                chart.onpointerdown=e=>{
                    start=point(e);
                    map=maps.find(m=>start.x>=m.x0&&start.x<=m.x0+m.width&&start.y>=m.y0&&start.y<=m.y0+m.height);
                    if(map)chart.setPointerCapture(e.pointerId);
                };
                chart.onpointermove=e=>{
                    if(!map)return;
                    const end=point(e), inside=(x,a,b)=>x>=Math.min(a,b)-3&&x<=Math.max(a,b)+3;
                    const selected=[];
                    for(let i=0;i<rows.length;i++)if(inside(map.x(i),start.x,end.x)&&inside(map.y(i),start.y,end.y))selected.push(i);
                    highlight(selected);
                };
                chart.onpointerup=e=>{chart.onpointermove(e);map=null};
                chart.onpointercancel=()=>{map=null};
            }
            group.onchange=mode.onchange=draw;
            pick.oninput=()=>highlight([+pick.value-1]);
            d.ontoggle=()=>highlight(ids);
            draw();
        };
    }
    const curves=figures.map(f=>f.querySelector('svg.curve[data-points]')).filter(Boolean);
    for(const figure of figures) {
        const chart=figure.querySelector('.fig-frame svg');
        if(!chart)continue;
        figure.querySelector('.figure-tools').append(png(chart,figure.id));
        if(chart.classList.contains('parallel'))dimensions(figure,chart);
        if(curves.includes(chart))curvePanel(figure,chart,curves);
    }
})();
