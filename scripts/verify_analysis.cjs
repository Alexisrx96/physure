// Build the CLI first. Requires Playwright with Edge (Windows) or Chromium.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const {pathToFileURL}=require('node:url');
const {execFileSync}=require('node:child_process');
process.chdir(path.resolve(__dirname,'..'));
const windows=process.platform==='win32';
const dir='target/report-check';
fs.mkdirSync(dir,{recursive:true});
const source=dir+'/analysis.phs', file=dir+'/analysis.html';
fs.writeFileSync(source,`use * from plot
plot(vector(1,2,3), vector(3,5,7), "Calibration")
plot(vector(1,2,3), vector(0,2,4), "Baseline")
plot_nd(vector(vector(1,1,7), vector(2,2,7), vector(3,3,7)))
`);
execFileSync('target/debug/phs'+(windows?'.exe':''),[source,'--html','--no-open','-o',file]);
(async()=>{
    const browser=await chromium.launch({channel:windows?'msedge':undefined,headless:true});
    try {
        const p=await browser.newPage({offline:true});
        p.setDefaultTimeout(5000);
        const errors=[];
        p.on('pageerror',e=>errors.push(e.message));
        await p.goto(pathToFileURL(path.resolve(file)).href);
        // fallback
        const curve=p.locator('#figure-1 .inspect');
        await curve.locator('summary').click();
        await curve.locator('dd').nth(2).waitFor({ state: 'visible' });
        assert.deepEqual(await curve.locator('dd').allTextContents().then(a=>a.slice(1)),['2','10']);
        await curve.getByLabel('Overlay').selectOption('1');
        await curve.getByLabel('Log y').check();
        assert.match(await curve.innerText(),/positive/);
        await curve.getByLabel('Log y').uncheck();
        await curve.getByLabel('View').selectOption('1');
        assert.deepEqual(await curve.locator('dd').allTextContents(),['2','1','1','0']);
        await curve.getByLabel('View').selectOption('2');
        const download=async button=>{
            const event=p.waitForEvent('download');
            await button.click();
            return fs.readFileSync(await (await event).path());
        };
        const csv=await download(curve.getByText('Residual CSV'));
        assert.match(csv.toString(),/3,7,7,0/);
        const image=await download(p.locator('#figure-1 .figure-tools').getByText('PNG'));
        assert.equal(image.readUInt32BE(16),2400);
        const nd=p.locator('#figure-3 .inspect');
        await nd.locator('summary').click();
        assert.match(await nd.innerText(),/100\.00%/);
        const scores=(await download(nd.getByText('Scores CSV'))).toString().trim().split('\n').slice(1).map(s=>s.split(',').map(Number));
        assert(Math.abs(Math.abs(scores[0][1])-Math.SQRT2)<1e-10);
        assert(scores.every(row=>Math.abs(row[2])<1e-10));
        await nd.getByLabel('Clusters').selectOption('1');
        await nd.getByRole('button',{name:/Group 1/}).click();
        assert(await p.locator('.parallel .brushed').count()>0);
        assert.match((await download(nd.getByText('Scores CSV'))).toString(),/PC2,group/);
        await nd.getByLabel('Projection').selectOption('1');
        assert.equal(await nd.locator('rect').count(),9);
        await nd.getByLabel('Highlight sample').fill('2');
        assert.equal(await p.locator('.parallel .brushed').count(),1);
        await nd.locator('summary').click();
        await p.locator('.parallel.brushing').waitFor({state:'detached'});
        await p.setViewportSize({width:390,height:844});
        assert(await p.evaluate(()=>document.body.scrollWidth<=innerWidth));
        assert.deepEqual(errors,[]);
        console.log('PASS slope, area, regression, overlays, logs, PNG, PCA, matrix, brushing and mobile');
    }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
