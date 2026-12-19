const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const path=require('node:path');
const {pathToFileURL}=require('node:url');
const fs=require('node:fs');
const {execFileSync}=require('node:child_process');

process.chdir(path.resolve(__dirname,'..'));
const windows=process.platform==='win32';
const cli=path.resolve('target/debug', windows?'phs.exe':'phs');
const dir=path.resolve('target/report-check');
fs.mkdirSync(dir,{recursive:true});
fs.writeFileSync(path.join(dir,'same-line.phs'),'a = 1; b = 2\nc = 3\n');
fs.writeFileSync(path.join(dir,'symbolic.phs'),'use * from plot\nlimit = 1\nplot("sin(x)", "x", 0, limit)\n');
fs.writeFileSync(path.join(dir,'duo.phs'),[
    '# @motion: time xa ya','# @motion: time xb yb',
    'time = 1 s','xa = 2 m/s * time','ya = 3 m/s * time',
    'xb = 4 m/s * time','yb = 1 m/s * time'
].join('\n'));
const sequenceExample=fs.readFileSync('docs/tutorials/surface_sequence.phs','utf8');
fs.writeFileSync(path.join(dir,'different-grid.phs'),sequenceExample.replace('.. 4 m','.. 5 m'));
for(const [file,theme,source] of [
    ['lab','interactive','docs/tutorials/flight_lab.phs'],
    ['engineering','engineering','docs/tutorials/phs_primer.phs'],
    ['graphs','academic','docs/tutorials/plot_gallery.phs'],
    ['symbolic','interactive',path.join(dir,'symbolic.phs')],
    ['different-grid','academic',path.join(dir,'different-grid.phs')],
    ['sequence','academic','docs/tutorials/surface_sequence.phs'],
    ['duo','interactive',path.join(dir,'duo.phs')],
    ['same-line','interactive',path.join(dir,'same-line.phs')]
]){
    execFileSync(cli,[source,'--html','--theme',theme,'--no-open','-o',path.join(dir,file+'.html')]);
}

(async()=>{
    const browser=await chromium.launch({channel:windows?'msedge':undefined,headless:true,args:['--enable-unsafe-swiftshader']});
    try{
        const p=await browser.newPage({viewport:{width:1240,height:920},offline:true});
        p.setDefaultTimeout(20000);
        const errors=[];p.on('pageerror',e=>{errors.push(e.message);console.log('ERROR',e.message.slice(0,220))});
        const open=async file=>p.goto(pathToFileURL(path.join(dir,file+'.html')).href);
        const button=name=>p.getByRole('button',{name,exact:true});
        const wait=async s=>p.waitForFunction(s);
        const shot=(el,name)=>el.screenshot({path:path.join(dir,name+'.png')});
        await open('lab');
        await wait("!document.querySelector('.status').textContent.includes('Checking')");
        console.log(await p.locator('.status').innerText());
        await p.screenshot({path:path.join(dir,'lab-screen.png')});
        assert.equal(await p.locator('.parameters label').count(),5);
        await button('Pin scenario').click();
        await p.getByLabel('speed value').fill('30');
        await button('Sweep').click();
        await wait("document.querySelector('.live-output').textContent.includes('900')");
        assert.match(await p.locator('.scenario-summary').innerText(),/\+500 J/);
        await p.locator('#lab').getByLabel('Playback speed').selectOption('2');
        await button('Play').click();
        await wait("Number(document.querySelector('#lab [aria-label=\"Animation frame\"]').value)>0");
        await button('Pause').click();
        await shot(p.locator('#lab'),'experiment');
        assert(+await p.locator('#lab').getByLabel('Animation frame').inputValue()>0);
        await p.locator('#lab').getByLabel('Animation frame').fill('10');
        await button('Step').click();
        assert.equal(await p.locator('#lab').getByLabel('Animation frame').inputValue(),'11');
        await button('Back one').click();
        assert.equal(await p.locator('#lab').getByLabel('Animation frame').inputValue(),'10');
        await button('Motion').click();
        await p.getByLabel('Motion frame').fill('20');
        const motion=await p.locator('.study output').innerText();
        const [,x,y]=motion.match(/xpos = ([\d.]+) m.*ypos = ([\d.]+) m/);
        assert(Math.abs(Number(x)-450/9.81)<1e-5);
        assert(Math.abs(Number(y)-225/9.81)<1e-5);
        const axes=await p.locator('.study svg text').allTextContents();
        assert.deepEqual(axes.slice(-2),['ypos (m)','xpos (m)']);
        await shot(p.locator('#lab'),'motion');
        await button('Sensitivity').click();
        await wait("document.querySelector('.study').textContent.includes('slope')");
        console.log(await p.locator('.study').innerText());
        await button('Monte Carlo').click();
        await p.locator('.study .distribution').waitFor();
        console.log(await p.locator('.study').innerText());
        const [download]=await Promise.all([p.waitForEvent('download'),button('Save inputs').click()]);
        const saved=fs.readFileSync(await download.path());
        await button('Restore pin').click();
        await wait("document.querySelector('.live-output').textContent.includes('400')");
        const upload=buffer=>p.locator('.scenario-tools [type=file]').setInputFiles({name:'inputs.json',mimeType:'application/json',buffer});
        await upload(Buffer.from('{}'));
        await wait("document.querySelector('#lab .status').textContent.includes('Cannot load')");
        assert.equal(await p.getByLabel('speed value').inputValue(),'20');
        await upload(saved);
        await wait("document.querySelector('.live-output').textContent.includes('900')");
        assert.equal(await p.getByLabel('speed value').inputValue(),'30');
        await button('Clear pin').click();
        await p.getByLabel('Vary input').selectOption({label:'angle'});
        await p.getByLabel('Track result').selectOption({index:await p.locator('[aria-label="Track result"] option').count()-1});
        await p.getByLabel('angle value').fill('15');
        await button('Sweep').click();
        await p.getByRole('button',{name:/^Apply max/}).click();
        assert.equal(await p.getByLabel('angle value').inputValue(),'45');
        await wait("document.querySelector('.live-output').textContent.includes('900')");
        await button('Reset inputs').press('Enter');
        await wait("document.querySelector('.live-output').textContent.includes('400')");
        await p.locator('.curve').first().click();
        await button('Annotate').click();
        await p.getByPlaceholder('Observation for this sample').fill('Peak');
        assert.equal(await p.locator('.notes label').count(),1);
        await p.setViewportSize({width:390,height:844});
        assert(await p.evaluate(()=>document.body.scrollWidth<=innerWidth));
        await p.setViewportSize({width:1240,height:920});
        await open('duo');
        await button('Motion').click();
        await p.getByLabel('Motion frame').fill('20');
        const rates=await p.locator('.rate').innerText();
        assert.match(rates,/v ≈ \(2, 3\) m \/ s/);
        assert.match(rates,/v ≈ \(4, 1\) m \/ s/);
        assert.match(await p.locator('.study').innerText(),/yb = 1 m/);
        await button('Step').click();
        assert.match(await p.locator('.study').innerText(),/yb = 1.05 m/);
        await button('Apply frame').click();
        assert.equal(await p.getByLabel('time value').inputValue(),'1.05');
        await open('symbolic');
        const checkCurve=async curve=>{
            const points=(await curve.getAttribute('data-points')).split(' ');
            assert.equal(points.length,101);
            for(const i of [0,50,100]){
                const [x,y]=points[i].split(',').map(Number);
                assert.equal(x,i/100);
                assert(Math.abs(y-Math.sin(x))<1e-12);
            }
        };
        await checkCurve(p.locator('figure svg.curve'));
        await checkCurve(p.frameLocator('.live-plots iframe').locator('svg.curve'));
        await open('same-line');
        assert.match(await p.locator('#lab .status').innerText(),/one statement per line/);
        assert.equal(await p.locator('.parameters').count(),0);
        await open('sequence');
        const sequence=p.locator('#sequence');
        const peaks=[];
        for(let i=1;i<=3;i++){
            await p.getByLabel('Surface frame').fill(String(i));
            const peak=await sequence.locator('svg circle').getAttribute('cx');
            peaks.push(Number(peak));
            assert.match(await sequence.innerText(),/z \(m\) = 5/);
        }
        assert(peaks[0]<peaks[1] && peaks[1]<peaks[2]);
        await button('Play surfaces').click();
        await wait("document.querySelector('[aria-label=\"Surface frame\"]').value!=='3'");
        await button('Pause surfaces').click();
        await shot(sequence,'sequence');
        await open('different-grid');
        assert.match(await p.locator('#sequence').innerText(),/identical grids/);
        assert.equal(await p.locator('#sequence svg').count(),0);
        await open('engineering');
        assert(await p.locator('#result-15 details[open]').count());
        await shot(p.locator('#result-15'),'energy');
        await open('graphs');
        const nd=p.locator('figure').first();
        await nd.getByText('Filter and reorder axes').click();
        await nd.getByPlaceholder('Minimum').fill('45');
        assert.equal(await nd.locator('.sample:visible').count(),3);
        await button('Move right').click();
        await button('Clear filter').click();
        await nd.getByText('Filter and reorder axes').click();
        await nd.getByText('Correlations and scatterplot').click();
        await nd.locator('details[open] button').nth(3).click();
        assert.equal(await nd.locator('details[open] circle').count(),5);
        await shot(nd.locator('details[open]'),'correlations');
        const surface=p.locator('#figure-3 details');
        await surface.locator('summary').click();
        await surface.locator('[type=checkbox]').check();
        assert((await surface.locator('svg g path').count())>0);
        await surface.locator('[type=range]').fill('19');
        await shot(surface,'heatmap');
        await button('Streamlines').click();
        assert((await p.locator('#figure-4 svg g path').count())>0);
        await p.setViewportSize({width:390,height:844});
        assert(await p.evaluate(()=>document.body.scrollWidth<=innerWidth));
        assert.deepEqual(errors,[]);
        console.log('PASS scenarios, sampled extrema, simulations, sensitivity, motion, surface frames, graphs, mobile');
    }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
