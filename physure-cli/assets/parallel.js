function initParallel(chart) {
    const frame = chart.parentElement;
    const samples = [...chart.querySelectorAll('.sample')];
    const axes = [...chart.querySelectorAll('g[transform] text:first-child')];
    const order = axes.map((_,i)=>i);
    const controls = element('div', undefined, 'samples');
    const readout = element('output');
    let baseline = null;
    let selected = null;
    const compare = action(compareLabel, () => {
        if (baseline) {
            selected = baseline;
            baseline = null;
        } else {
            baseline = selected;
            selected = null;
        }
        update();
    });
    const number = value => Number(Number(value).toPrecision(7));
    function update() {
        for (const sample of samples) {
            const active = sample === selected || sample === baseline;
            sample.classList.toggle('selected', active);
            sample.control.setAttribute('aria-pressed', active);
        }
        chart.classList.toggle('filtered', !!(selected || baseline));
        compare.hidden = samples.length < 2 || !(selected || baseline);
        compare.textContent = baseline ? cancelLabel : compareLabel;
        readout.replaceChildren();
        const rows = [baseline, selected].filter(Boolean);
        if (!rows.length) return;
        const dots = rows.map(row => row.querySelectorAll('circle'));
        order.forEach(i => {
            const axis = axes[i];
            const cell = element('div');
            cell.append(element('b', axis.textContent));
            rows.forEach((row, j) => {
                const value = element('span', row.control.textContent + '   ' + number(dots[j][i].dataset.value));
                value.style.color = row.getAttribute('fill');
                cell.append(value);
            });
            if (baseline && selected) {
                const diff = number(Number(dots[1][i].dataset.value) - Number(dots[0][i].dataset.value));
                cell.append(element('span', 'Δ   ' + (diff > 0 ? '+' : '') + diff));
            }
            readout.append(cell);
        });
    }
    samples.forEach((row, i) => {
        const button = action('#' + (i + 1), () => {
            if (row === baseline) baseline = null;
            else selected = row === selected ? null : row;
            update();
        });
        button.style.setProperty('--series', row.getAttribute('fill'));
        row.onclick = () => button.click();
        row.control = button;
        controls.append(button);
    });
    const settings=panel('Filter and reorder axes');
    const tools=element('div',undefined,'plot-actions');
    const select=element('select');
    select.setAttribute('aria-label','Dimension');
    axes.forEach((axis,i)=>select.add(new Option(axis.textContent,i)));
    const lower=element('input'),upper=element('input');
    for(const box of [lower,upper]){
        box.type='number';box.step='any';box.style.width='8rem';
    }
    lower.placeholder='Minimum';upper.placeholder='Maximum';
    const info=element('output');
    const coordinates=samples.map(row=>[...row.querySelectorAll('circle')]);
    const positions=coordinates[0].map(dot=>dot.getAttribute('cx'));
    function filter(){
        const min=lower.value===''?-Infinity:+lower.value, max=upper.value===''?Infinity:+upper.value;
        let count=0;
        samples.forEach((row,i)=>{
            const v=+coordinates[i][+select.value].dataset.value;
            const show=v>=min && v<=max;
            row.style.display=show?'':'none';row.control.hidden=!show;
            if(show) count++;
            if(!show && selected===row)selected=null;
            if(!show && baseline===row)baseline=null;
        });
        info.textContent=count+' of '+samples.length+' visible · table, correlations and exports use all samples.';
        update();
    }
    function reorder(delta){
        const i=order.indexOf(+select.value), j=i+delta;
        if(j<0||j>=order.length)return;
        [order[i],order[j]]=[order[j],order[i]];
        order.forEach((column,k)=>{
            axes[column].parentElement.setAttribute('transform','translate('+positions[k]+' 0)');
            coordinates.forEach(row=>row[column].setAttribute('cx',positions[k]));
        });
        samples.forEach((row,i)=>row.querySelector('polyline').setAttribute('points',
            order.map((column,k)=>positions[k]+','+coordinates[i][column].getAttribute('cy')).join(' ')));
        update();
    }
    const clear=()=>{lower.value=upper.value='';filter()};
    select.onchange=clear;lower.oninput=upper.oninput=filter;
    tools.append(select,action('Move left',()=>reorder(-1)),action('Move right',()=>reorder(1)),
        lower,upper,action('Clear filter',clear),info);
    settings.append(tools);frame.after(settings);
    controls.append(compare);
    frame.before(controls, readout);
    update();
}
