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
const source=dir+'/fields.phs', file=dir+'/fields.html';
fs.writeFileSync(source,`use * from plot
plot_field("y", "-x", "Clockwise flow")
plot_field("x", "y", "Expansion")
plot_field("0", "0", "Still")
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
        const panels=p.locator('.inspect');
        for(const [k,div,curl] of [[0,0,-2],[1,2,0],[2,0,0]]) {
            const panel=panels.nth(k);
            await panel.locator('summary').click();
            await panel.getByLabel('Field quantity').selectOption('6');
            await panel.getByLabel('Inspect field sample').fill('38');
            const button=panel.getByText('Field CSV');
            const event=p.waitForEvent('download');
            await button.click();
            const csv=fs.readFileSync(await (await event).path(),'utf8').trim().split('\n');
            assert.equal(csv.length,145);
            for(const row of csv.slice(1)) {
                const values=row.split(',').map(Number);
                assert(Math.abs(values[5]-div)<1e-10);
                assert(Math.abs(values[6]-curl)<1e-10);
            }
            const play=panel.getByText('Play particles');
            if(k===2)assert(await play.isDisabled());
            if(k===0) {
                const particle=panel.locator('circle').nth(26);
                const y=Number(await particle.getAttribute('cy'));
                await play.click();
                await p.waitForFunction(y=>Number(document.querySelectorAll('.inspect circle')[26].getAttribute('cy'))>y+2,y);
                await panel.getByText('Pause particles').click();
                await panel.getByText('Reset particles').click();
                assert.equal(Number(await particle.getAttribute('cy')),y);
            }
        }
        await p.setViewportSize({width:390,height:844});
        assert(await p.evaluate(()=>document.body.scrollWidth<=innerWidth));
        assert.deepEqual(errors,[]);
        console.log('PASS divergence, curl, boundary samples, animated paths, reset and mobile');
    }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
