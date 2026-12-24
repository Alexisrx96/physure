// Build with cargo build -p physure-cli. Requires Playwright and Chromium or Edge.
const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { execFileSync } = require('node:child_process');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

process.chdir(path.resolve(__dirname, '..'));
const windows = process.platform === 'win32';
const phs = path.resolve('target/debug', windows ? 'phs.exe' : 'phs');
const dir = fs.mkdtempSync(path.resolve('target/publication-'));
const source = 'docs/tutorials/pendulum_report.phs';

function report(name, file = source, ...args) {
    const out = path.join(dir, name);
    execFileSync(phs, ['report', file, '--no-open', '-o', out, ...args]);
    return out;
}

function parseRunJson(html) {
    const match = html.match(/const\s+run\s*=\s*(\{[\s\S]*?\});/);
    assert.ok(match, 'Expected embedded `const run = {...};` in HTML');
    return JSON.parse(match[1]);
}

function extractNumeric(entry) {
    const raw = entry.value ?? entry.nominal ?? entry.result ?? entry.formatted ?? '';
    if (typeof raw === 'number') return raw;
    if (raw && typeof raw === 'object' && typeof raw.value === 'number') return raw.value;
    const m = String(raw).match(/-?\d+(?:\.\d+)?(?:e[+-]?\d+)?/i);
    assert.ok(m, `Could not parse numeric value for ${entry.name}: ${JSON.stringify(raw)}`);
    return Number(m[0]);
}

(async () => {
    let browser;
    try {
        const htmlPath = report('pendulum_report.html');
        const html = fs.readFileSync(htmlPath, 'utf8');
        const run = parseRunJson(html);

        assert.ok(Array.isArray(run.results) && run.results.length > 0, 'run.results must be non-empty');
        const byName = new Map();
        for (const r of run.results) {
            assert.equal(typeof r.name, 'string', 'result.name must be string');
            assert.equal(typeof r.line, 'number', 'result.line must be number');
            assert.ok(Array.isArray(r.parents), `result.parents for ${r.name} must be array`);
            for (const p of r.parents) {
                assert.equal(typeof p, 'number', `parent line in ${r.name} must be number`);
                assert.ok(p < r.line, `parent line ${p} must precede ${r.name} line ${r.line}`);
            }
            byName.set(r.name, r);
        }

        const length = byName.get('length');
        const gravity = byName.get('gravity');
        const ratio = byName.get('ratio');
        const period = byName.get('period');
        const frequency = byName.get('frequency');
        assert.ok(length && gravity && ratio && period && frequency, 'Missing expected variables in run.results');

        const sorted = (arr) => [...arr].sort((a, b) => a - b);
        assert.deepEqual(sorted(length.parents), []);
        assert.deepEqual(sorted(gravity.parents), []);
        assert.deepEqual(sorted(ratio.parents), sorted([length.line, gravity.line]));
        assert.deepEqual(sorted(period.parents), [ratio.line]);
        assert.deepEqual(sorted(frequency.parents), [period.line]);

        assert.ok(Array.isArray(period.trace) && period.trace.length > 0, 'period.trace must be non-empty array');
        for (const step of period.trace) {
            assert.equal(typeof step.formula, 'string', 'trace step.formula must be string');
            assert.equal(typeof step.substituted, 'string', 'trace step.substituted must be string');
        }

        const expectedPeriod = 2 * Math.PI * Math.sqrt(1.0 / 9.81);
        const actualPeriod = extractNumeric(period);
        assert.ok(
            Math.abs(actualPeriod - expectedPeriod) < 1e-4,
            `Expected period ~${expectedPeriod}, got ${actualPeriod}`
        );

        browser = await chromium.launch(windows ? { channel: 'msedge' } : {});
        const context = await browser.newContext({ offline: true, viewport: { width: 1280, height: 900 } });
        const page = await context.newPage();
        await page.goto(pathToFileURL(htmlPath).href, { waitUntil: 'load' });

        await page.locator('details#dependency-map > summary').click();
        assert.equal(await page.locator('details#dependency-map').getAttribute('open'), '');

        const select = page.locator('#dependency-target');
        const options = await select.locator('option').evaluateAll((els) =>
            els.map((el) => ({ value: el.value, text: (el.textContent || '').trim() }))
        );
        const periodOpt = options.find((o) => o.value === 'period' || /\bperiod\b/i.test(o.text));
        assert.ok(periodOpt, `No #dependency-target option matching period: ${JSON.stringify(options)}`);
        await select.selectOption(periodOpt.value);

        const svg = page.locator('#dependency-map svg');
        await svg.waitFor({ state: 'visible' });
        const svgBox = await svg.boundingBox();
        assert.ok(svgBox && svgBox.width > 0 && svgBox.height > 0, '#dependency-map svg must render');
        await svg.screenshot({ path: path.resolve('target/dependency-map.png') });

        const traceEl = page.locator(`#result-${period.line} .derivation-trace`);
        assert.ok((await traceEl.count()) > 0, `Expected #result-${period.line} .derivation-trace`);

        const proseHrefs = await page.locator('.latex-prose a').evaluateAll((els) =>
            els.map((a) => a.getAttribute('href'))
        );
        assert.ok(proseHrefs.includes(`#result-${period.line}`), `Missing prose link #result-${period.line}`);
        assert.ok(proseHrefs.includes('#figure-1'), 'Missing prose link #figure-1');

        const headings = await page.locator('h1, h2, h3, h4').allTextContents();
        assert.ok(headings.some((h) => h.includes('Initial conditions')), 'Missing Initial conditions heading');
        assert.ok(headings.some((h) => h.includes('Oscillation period')), 'Missing Oscillation period heading');

        await page.setViewportSize({ width: 375, height: 812 });
        const overflow = await page.evaluate(() => ({
            scrollWidth: document.documentElement.scrollWidth,
            clientWidth: document.documentElement.clientWidth,
        }));
        assert.ok(
            overflow.scrollWidth <= overflow.clientWidth,
            `Mobile horizontal overflow: ${overflow.scrollWidth} > ${overflow.clientWidth}`
        );

        console.log('All derivation and UI checks passed.');
    } finally {
        if (browser) await browser.close();
        fs.rmSync(dir, { recursive: true, force: true });
    }
})();
