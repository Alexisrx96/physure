// A sequence displays only sampled frames. Each uses the same projection and colour range.
(function surfaceSequence() {
    const source=decode64(document.querySelector('#source a[download]').href.split(',')[1]);
    const directive=source.match(/^# @sequence:[ \t]*(.*)$/m);
    if(!directive)return;
    const section=element('section');
    section.id='sequence';
    section.append(element('h2','Surface sequence'));
    document.querySelector('#calculations').before(section);
    function grid(n){
        const iframe=document.querySelector('#figure-'+n+' iframe');
        if(!iframe)return;
        const html=decode64(iframe.src.split(',')[1]);
        const metadata=html.match(/<script id="physure-grid" type="application\/json">([^<]+)/);
        if(!metadata)return;
        const [x,y,z]=JSON.parse(metadata[1]);
        const labels=[...html.matchAll(/<em style="color:#64748b">\(([^<]+)\)<\/em>/g)].map(m=>m[1]);
        if(labels.length!==3 || z.length!==x.length*y.length || !z.every(Number.isFinite))return;
        return {x,y,z,labels,title:iframe.title,n};
    }
    const ids=directive[1].trim().split(/\s+/);
    const frames=ids.length>1 && ids.every(n=>/^[1-9]\d*$/.test(n)) ? [...new Set(ids)].map(grid) : [];
    const first=frames[0];
    const matches=(a,b)=>a.length===b.length && a.every((v,i)=>v===b[i]);
    if(!first || frames.some(f=>!f || !matches(f.labels,first.labels) || !matches(f.x,first.x) || !matches(f.y,first.y))){
        section.append(element('p','Choose two or more surface figure numbers with identical grids and axis units.'));
        return;
    }
    const byId=new Map(frames.map(f=>[f.n,f]));
    const {x,y,labels}=first;
    const range=frames.reduce(([lo,hi],f)=>{
        for(const v of f.z){lo=Math.min(lo,v);hi=Math.max(hi,v);}
        return [lo,hi];
    },[Infinity,-Infinity]);
    const [lo,hi]=range;
    const fraction=v=>hi===lo ? .5 : (v-lo)/(hi-lo);
    const svg=graphic('svg',{viewBox:'0 0 720 400',role:'img','aria-label':'Projected surface with a fixed vertical scale'});
    svg.style.cssText='display:block;width:100%;max-height:55vh;background:#f5f9fa';
    const text=(u,v,label)=>{
        const node=graphic('text',{x:u,y:v,'text-anchor':'middle','font-size':14,fill:'#264457'});
        node.textContent=label;
        svg.append(node);
    };
    const scrub=element('input'),speed=element('select');
    scrub.type='range';scrub.min=1;scrub.max=ids.length;scrub.step=1;
    scrub.setAttribute('aria-label','Surface frame');
    speed.setAttribute('aria-label','Surface playback speed');
    for(const fps of [1,2,4,8])speed.add(new Option(fps+' fps',fps));
    speed.value='2';
    const info=element('a'),stats=element('div'),bar=element('div',undefined,'plot-actions');
    let clock;
    function pause(){
        clearInterval(clock);
        play.textContent='Play surfaces';
    }
    function start(){
        pause();
        play.textContent='Pause surfaces';
        clock=setInterval(()=>draw(+scrub.value%ids.length+1),1000/+speed.value);
    }
    const play=action('Play surfaces',()=>play.textContent==='Play surfaces'?start():pause());
    speed.onchange=()=>{if(play.textContent==='Pause surfaces')start();};
    scrub.oninput=()=>{pause();draw(+scrub.value);};
    document.addEventListener('visibilitychange',()=>{if(document.hidden)pause();});
    bar.append(play,scrub,speed,info);
    section.append(bar,svg,stats,element('small','Each frame is a saved grid. Height and colour share the same limits across frames. Playback speed is illustrative.'));
    function draw(index){
        scrub.value=index;
        const frame=byId.get(ids[index-1]);
        info.textContent='Frame '+index+' / '+ids.length+'  ·  '+frame.title;
        info.href='#figure-'+frame.n;
        svg.replaceChildren();
        const {z}=frame;
        let peak=0;
        const points=z.map((v,i)=>{
            if(v>z[peak])peak=i;
            const a=(i%x.length)/(x.length-1),b=Math.floor(i/x.length)/(y.length-1);
            return [360+272*(a-b),170+91*(a+b)-152*fraction(v)];
        });
        // Back to front, with the origin at the far corner.
        for(let r=0;r<y.length-1;r++)for(let c=0;c<x.length-1;c++){
            const k=r*x.length+c;
            const indices=[k,k+1,k+x.length+1,k+x.length];
            const t=indices.reduce((sum,j)=>sum+fraction(z[j])/4,0);
            const fill='rgb('+[26+201*t*t,64+143*t,109+99*t-173*t*t].map(Math.round).join(',')+')';
            const cell=graphic('polygon',{points:indices.map(i=>points[i]).join(' '),fill,stroke:'#1b415e','stroke-width':.55});
            svg.append(cell);
        }
        const [px,py]=points[peak];
        svg.append(graphic('circle',{cx:px,cy:py,r:5,fill:'#a33e11',stroke:'#fff','stroke-width':2}));
        text(516,342,labels[0]+'   '+digits(x[0])+' → '+digits(x.at(-1)));
        text(204,342,labels[1]+'   '+digits(y[0])+' → '+digits(y.at(-1)));
        text(360,384,labels[2]+'   '+digits(lo)+' … '+digits(hi));
        stats.textContent='Sampled maximum   ·   '+labels[2]+' = '+digits(z[peak])+'   ·   '+
            labels[0]+' = '+digits(x[peak%x.length])+'   ·   '+labels[1]+' = '+digits(y[Math.floor(peak/x.length)]);
    }
    draw(1);
})();
