// Build with cargo build -p physure-cli. Requires Playwright and Chromium or Edge.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const {execFileSync}=require('node:child_process');
const path=require('node:path');
const {pathToFileURL}=require('node:url');
const {createHash}=require('node:crypto');
process.chdir(path.resolve(__dirname,'..'));
const windows=process.platform==='win32';
const phs=path.resolve('target/debug',windows?'phs.exe':'phs');
const dir=fs.mkdtempSync(path.resolve('target/publication-'));
const source='docs/tutorials/flight_lab.phs';
function report(name,file=source,...args) {
    const out=path.join(dir,name);
    execFileSync(phs,['report',file,'--no-open','-o',out,...args]);
    return out;
}
(async()=>{
    const bundle=report('flight.physure',source,'--theme','laboratory','--bundle');
    const read=file=>fs.readFileSync(path.join(bundle,file));
    const manifest=JSON.parse(read('manifest.json'));
    for (const [file,hash] of Object.entries(manifest.sha256))
        assert.equal(createHash('sha256').update(read(file)).digest('hex'),hash);
    assert.equal(read('experiment.phs').toString(),fs.readFileSync(source,'utf8'));
    assert.equal(JSON.parse(read('validation/checks.json')).references.filter(c=>c.passed).length,2);
    assert(read('report.tex').includes('\\end{document}'));
    assert(read('figures/01.svg').includes('class="curve"'));
    const browser=await chromium.launch({channel:windows?'msedge':undefined,args:['--enable-unsafe-swiftshader']});
    try{
        const page=await browser.newPage({offline:true,viewport:{width:1320,height:930}});
        page.setDefaultTimeout(8000);
        const errors=[];
        page.on('pageerror',e=>errors.push(e.message));
        const open=file=>page.goto(pathToFileURL(file).href);
        const shot=name=>page.screenshot({path:'target/'+name+'.png'});
        const btn=name=>page.getByRole('button',{name,exact:true});
        await open(path.join(bundle,'report.html'));
        await page.locator('.parameters').waitFor();
        await shot('publication');
        assert.equal(await page.locator('.highlights a').count(),3);
        assert.equal(await page.locator('#references.failed').count(),0);
        const checkPrint=async()=>{
            await page.emulateMedia({media:'print'});
            await page.evaluate(()=>window.dispatchEvent(new Event('beforeprint')));
            for(const frame of page.frames()) {
                assert.equal(await frame.locator('button:visible, input:visible, select:visible, textarea:visible, [download]:visible, details:not([open]) summary:visible').count(),0);
            }
            assert(await page.locator('#evidence details[open] dd:visible').count());
            assert(await page.locator('summary:visible').evaluateAll(items=>items.every(el=>getComputedStyle(el).display==='block')));
            await page.evaluate(()=>window.dispatchEvent(new Event('afterprint')));
            await page.emulateMedia({media:'screen'});
            assert.equal(await page.locator('#evidence details[open]').count(),0);
            assert(await btn('Print').isVisible());
        };
        await checkPrint();
        await btn('Night').click();
        await shot('publication-dark');
        await btn('Night').click();
        await page.keyboard.press('/');
        await page.getByRole('searchbox').fill('distance');
        await page.getByRole('searchbox').press('Enter');
        await page.waitForURL(/#result-/);
        await btn('Present').click();
        await page.keyboard.press('ArrowRight');
        assert.match(await page.locator('.deck span[aria-live]').innerText(),/^2 \//);
        await page.keyboard.press('Escape');
        await page.locator('.deck').waitFor({state:'detached'});
        assert.equal(await page.locator('main figure').count(),1);
        await open(report('education.html',source,'--theme','educational','--language','es'));
        assert.equal(await page.locator('html').getAttribute('lang'),'es');
        await btn('Índice').click();
        await page.keyboard.press('Escape');
        assert(await page.locator('.calculation details[open]').count());
        await open(report('brief.html',source,'--theme','executive'));
        await page.locator('.highlights a').first().click();
        await page.locator('#calculations details[open]').first().waitFor();
        await open(report('slides.html',source,'--theme','presentation'));
        await page.locator('.deck[open]').waitFor();
        await page.keyboard.press('End');
        await page.keyboard.press('Escape');
        await open(report('figures.html','docs/tutorials/plot_gallery.phs'));
        const frame=page.frameLocator('#figure-3 iframe');
        await frame.getByText('Surface settings').click();
        await frame.getByLabel('Projection').selectOption({label:'Orthographic'});
        await frame.getByLabel('Cut at Z').fill('500');
        assert.notEqual(await frame.locator('#view-tools output').innerText(),'Off');
        await frame.getByLabel('Mesh lines').uncheck();
        await frame.getByLabel('Light').fill('1');
        await page.locator('#figure-3').screenshot({path:'target/cut.png'});
        await checkPrint();
        const rel=page.locator('figure').first();
        await rel.getByText('Correlations and scatterplot').press('Enter');
        await rel.getByLabel('95% normal covariance ellipse').check();
        assert(await rel.locator('svg[aria-label=Scatterplot] path').count());
        await page.setViewportSize({width:390,height:844});
        assert(await page.evaluate(()=>document.body.scrollWidth<=innerWidth));
        const bad=path.join(dir,'bad.phs');
        fs.writeFileSync(bad,'distance = 2 m\n# @reference: distance 9 0 m\n');
        await open(report('bad.html',bad));
        await page.locator('#references.failed[open]').waitFor();
        assert.deepEqual(errors,[]);
        console.log('PASS package hashes, references, language, slides, search, dark mode, mobile and covariance');
    }finally{await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1});
