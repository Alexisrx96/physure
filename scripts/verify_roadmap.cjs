// Build with: cargo build -p physure-cli. Requires Playwright and Chromium or Edge.
const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const { execFileSync } = require('node:child_process');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { createHash } = require('node:crypto');

process.chdir(path.resolve(__dirname, '..'));

const isWindows = process.platform === 'win32';
const phs = path.resolve('target/debug', isWindows ? 'phs.exe' : 'phs');
const TIMEOUT = 8000;

function sha256(filePath) {
  return createHash('sha256').update(fs.readFileSync(filePath)).digest('hex');
}

function runPhs(args, opts = {}) {
  return execFileSync(phs, args, {
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
    ...opts,
  });
}

function buildReport(name, extraArgs = []) {
  const src = path.join('docs', 'tutorials', `${name}.phs`);
  const out = path.resolve('target', `${name}.html`);
  runPhs(['report', src, '--no-open', '-o', out, ...extraArgs]);
  return out;
}

function extractRun(htmlPath) {
  const html = fs.readFileSync(htmlPath, 'utf8');
  const match = html.match(/^\s*const run = (.+);\s*$/m);
  assert.ok(match, `Missing single-line "const run = ...;" in ${htmlPath}`);
  return JSON.parse(match[1]);
}

async function openOfflinePage(browser, htmlPath, viewport) {
  const context = await browser.newContext({ viewport, offline: true });
  const page = await context.newPage();
  page.setDefaultTimeout(TIMEOUT);
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(err.message || String(err)));
  await page.goto(pathToFileURL(htmlPath).href, { waitUntil: 'load', timeout: TIMEOUT });
  return { context, page, pageErrors };
}

async function checkMobileNoOverflow(browser, htmlPath) {
  const { context, page, pageErrors } = await openOfflinePage(browser, htmlPath, {
    width: 390,
    height: 844,
  });
  try {
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - window.innerWidth
    );
    assert.ok(
      overflow <= 1,
      `390px horizontal overflow of ${overflow}px in ${path.basename(htmlPath)}`
    );
    assert.deepEqual(pageErrors, [], `Mobile page errors: ${pageErrors.join('; ')}`);
  } finally {
    await context.close();
  }
}

async function captureCropped(page, selector, outPath) {
  const loc = page.locator(selector).first();
  if ((await loc.count()) > 0 && (await loc.isVisible())) {
    await loc.screenshot({ path: outPath });
  } else {
    await page.screenshot({ path: outPath, fullPage: false });
  }
}

const examples = [
  {
    name: 'illustrations',
    shotSelector: '.sci-diag-card',
    async verify(page) {
      const svgs = await page.locator('.sci-diag-card svg').count();
      const errs = await page.locator('.sci-diag-error').count();
      assert.equal(svgs, 9, `Expected 9 .sci-diag-card svg, got ${svgs}`);
      assert.equal(errs, 0, `Expected 0 .sci-diag-error, got ${errs}`);
    },
  },
  {
    name: 'studio',
    shotSelector: 'dialog[open], [role="dialog"]',
    async verify(page) {
      const btn = page.getByRole('button', { name: /studio/i }).first();
      await btn.waitFor({ state: 'visible', timeout: TIMEOUT });
      await btn.click();
      const dialogCanvas = page.locator('dialog[open] canvas, [role="dialog"] canvas').first();
      await dialogCanvas.waitFor({ state: 'visible', timeout: TIMEOUT });
    },
  },
  {
    name: 'volume',
    shotSelector: '#volume',
    async verify(page) {
      const canvas = page.locator('#volume canvas').first();
      await canvas.waitFor({ state: 'visible', timeout: TIMEOUT });
      const slider = page.locator('#volume input[type="range"]').first();
      await slider.waitFor({ state: 'visible', timeout: TIMEOUT });
      const meta = page.locator('#volume .pv-print-meta').first();
      const beforeText = (await meta.count()) > 0 ? await meta.textContent() : '';
      const beforeImg = await canvas.evaluate((c) => c.toDataURL());
      await slider.evaluate((el) => {
        const min = Number(el.min || 0);
        const max = Number(el.max || 100);
        const cur = Number(el.value || 0);
        const next = Math.abs(cur - max) > Math.abs(cur - min) ? max : min;
        el.value = String(next);
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
      });
      await page.waitForTimeout(150);
      const afterText = (await meta.count()) > 0 ? await meta.textContent() : '';
      const afterImg = await canvas.evaluate((c) => c.toDataURL());
      assert.ok(
        beforeText !== afterText || beforeImg !== afterImg,
        'Volume slider interaction did not update canvas or print metadata'
      );
    },
  },
  {
    name: 'editorial',
    shotSelector: '#certificate',
    async verify(page, htmlPath) {
      for (const sel of ['#bibliography', '#diagnostics', '#certificate']) {
        await page.locator(sel).waitFor({ state: 'visible', timeout: TIMEOUT });
      }
      const run = extractRun(htmlPath);
      const results = Array.isArray(run.results)
        ? run.results
        : Object.values(run.results || {});
      const dist6 = results.find(
        (r) => r && (r.distance === 6 || r.name === 'distance' && Number(r.value) === 6 || String(r.label || r.id || '').includes('distance=6'))
      ) || (run.results && run.results['distance=6']);
      assert.ok(dist6, 'Expected run.results entry for distance=6');
      const partials = dist6.partials || dist6.sensitivities || dist6.derivatives;
      assert.ok(
        partials && Object.keys(partials).length > 0,
        'Expected run.results distance=6 to have non-empty partials'
      );
      const diagText = (await page.locator('#diagnostics').textContent()) || '';
      assert.match(diagText, /passed/i, 'Expected reference check to show passed in #diagnostics');
      assert.doesNotMatch(diagText, /failed:\s*[1-9]/i, 'Unexpected failed diagnostics in editorial');
    },
  },
  {
    name: 'multivariate',
    shotSelector: 'svg[aria-label*="Agglomerative dendrogram"]',
    async verify(page) {
      const summary = page
        .locator('summary', { hasText: 'Multivariate clustering, Pareto front & covariance' })
        .first();
      await summary.waitFor({ state: 'visible', timeout: TIMEOUT });
      const details = summary.locator('xpath=..');
      if (!(await details.evaluate((el) => el.open))) {
        await summary.click();
      }
      const dendro = details.locator('svg[aria-label*="Agglomerative dendrogram"]').first();
      await dendro.waitFor({ state: 'visible', timeout: TIMEOUT });
    },
  },
  {
    name: 'diagnostic',
    shotSelector: '#diagnostics',
    async verify(page) {
      await page.locator('#diagnostics').waitFor({ state: 'visible', timeout: TIMEOUT });
    },
  },
];

function verifyReproduceBundle(editorialHtmlPath) {
  const bundleDir = path.resolve('target', `road-bundle-${Date.now()}-${process.pid}`);
  assert.ok(!fs.existsSync(bundleDir), `Bundle dir already exists: ${bundleDir}`);
  runPhs([
    'report',
    path.join('docs', 'tutorials', 'editorial.phs'),
    '--no-open',
    '--bundle',
    '-o',
    bundleDir,
  ]);

  const verified = JSON.parse(runPhs(['reproduce', bundleDir, '--json']));
  assert.equal(verified.passed, true, 'Expected reproduce to pass on fresh bundle');
  runPhs(['diff', bundleDir, bundleDir, '--json']);

  const runPath = path.join(bundleDir, 'results.json');
  assert.ok(fs.existsSync(runPath), `Missing results.json in ${bundleDir}`);
  fs.appendFileSync(runPath, '\n/* corrupted-run */\n');

  let failed = false;
  try {
    const out = runPhs(['reproduce', bundleDir, '--json']);
    failed = JSON.parse(out).passed !== true;
  } catch {
    failed = true;
  }
  assert.ok(failed, 'Expected corrupted reproduce bundle verification to fail');
}

async function main() {
  const errors = [];
  let browser;
  try {
    browser = await chromium.launch({
      ...(isWindows ? { channel: 'msedge' } : {}),
      headless: true,
      args: ['--enable-unsafe-swiftshader'],
    });

    let editorialHtml = null;

    for (const ex of examples) {
      try {
        const htmlPath = buildReport(ex.name);
        if (ex.name === 'editorial') editorialHtml = htmlPath;

        const { context, page, pageErrors } = await openOfflinePage(browser, htmlPath, {
          width: 1280,
          height: 900,
        });
        try {
          await ex.verify(page, htmlPath);
          assert.deepEqual(pageErrors, [], `Desktop page errors: ${pageErrors.join('; ')}`);
          await captureCropped(
            page,
            ex.shotSelector,
            path.resolve('target', `road-${ex.name}.png`)
          );
        } finally {
          await context.close();
        }

        await checkMobileNoOverflow(browser, htmlPath);
        console.log(`PASS ${ex.name}`);
      } catch (err) {
        errors.push(`[${ex.name}] ${err && err.stack ? err.stack : String(err)}`);
        console.error(`FAIL ${ex.name}: ${err && err.message ? err.message : err}`);
      }
    }

    try {
      assert.ok(editorialHtml, 'editorial.html was not generated');
      verifyReproduceBundle(editorialHtml);
      console.log('PASS editorial reproduce bundle');
    } catch (err) {
      errors.push(`[reproduce] ${err && err.stack ? err.stack : String(err)}`);
      console.error(`FAIL reproduce: ${err && err.message ? err.message : err}`);
    }
  } finally {
    if (browser) await browser.close();
  }

  if (errors.length > 0) {
    console.error(`\nRoadmap verification failed with ${errors.length} error(s):\n`);
    for (const e of errors) console.error(e + '\n');
    process.exitCode = 1;
  } else {
    console.log('\nAll roadmap smoke checks passed.');
  }
}

main().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
