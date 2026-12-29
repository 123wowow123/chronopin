// Run against local production builds only. Block external traffic, images
// and writes to isolate timeline layout and rendering from media delivery.
import puppeteer from 'puppeteer';
import assert from 'node:assert/strict';
import { setTimeout as wait } from 'node:timers/promises';

let reference;
const browser = await puppeteer.launch({ headless: true });
try {
  for (const port of process.argv.slice(2)) {
    const base = 'http://127.0.0.1:' + Number(port);
    const page = await browser.newPage();
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    await page.setViewport({ width: 1280, height: 800 });
    await page.emulateTimezone('UTC');
    await page.setRequestInterception(true);
    page.on('request', req => {
      if (!req.url().startsWith(base + '/') || req.method() !== 'GET' || ['image', 'media'].includes(req.resourceType())) {
        void req.abort();
      } else void req.continue();
    });
    const response = await page.goto(base + '/', {waitUntil:'domcontentloaded'});
    assert.equal(response.status(), 200);
    await page.waitForSelector('[data-day] article');
    await wait(1800);
    const snapshot = () => page.evaluate(() => ({
      anchors: document.querySelectorAll('[id^="pin-"][data-start]').length,
      articles: document.querySelectorAll('[data-day] article').length,
      nodes: document.getElementsByTagName('*').length,
      end: [...document.querySelectorAll('[data-day]')].at(-1)?.dataset.day,
    }));
    const initial = await snapshot();
    const first = await page.$eval('[id^="pin-"][data-start]', el => el.id);
    for (let i=0; i<8; i++) {
      const before = await snapshot();
      await page.evaluate(() => scrollTo(0,document.documentElement.scrollHeight));
      await page.waitForFunction(end => [...document.querySelectorAll('[data-day]')].at(-1)?.dataset.day !== end,
        {timeout: 8000}, before.end);
      await wait(350);
    }
    await wait(600);
    const deep = await snapshot();
    // Rank and membership of every card in the current responsive columns.
    // Include offscreen anchors, exclude columns hidden by CSS.
    const ids = await page.evaluate(() => [...document.querySelectorAll('[id^="pin-"][data-start]')]
      .filter(el => el.getClientRects().length > 0).map(el => el.id));
    deep.inLayout = ids.length;
    reference ??= ids;
    assert.deepEqual(ids, reference, 'Loaded different sets of timeline cards');
    // Same reverse journey through already loaded pages, one step per frame.
    const frames = await page.evaluate(async () => {
      const next = () => new Promise(resolve => requestAnimationFrame(resolve));
      const times = [];
      let last = await next();
      for (let step=0; step<120; step++) {
        scrollBy(0,-120);
        const now = await next();
        times.push(now-last);
        last = now;
      }
      times.sort((a,b)=>a-b);
      return {p95: +times[113].toFixed(1), over33ms: times.filter(t=>t>33.34).length};
    });
    const client = await page.createCDPSession();
    await client.send('HeapProfiler.collectGarbage');
    const heapMiB = Math.round((await client.send('Runtime.getHeapUsage')).usedSize / 1048576 * 10) / 10;
    await page.evaluate(id => document.getElementById(id).scrollIntoView({block:'center'}), first);
    await page.waitForSelector('#'+first+' article', {visible:true,timeout:5000});
    await page.setViewport({width: 1600,height:900});
    await wait(500);
    const wide = await snapshot();
    await page.setViewport({width:390,height:844});
    await wait(500);
    await page.waitForFunction(() => [...document.querySelectorAll('[data-day] article')].some(el => {
      const rect = el.getBoundingClientRect();
      return rect.width && rect.top < innerHeight && rect.bottom > 0;
    }), {timeout:5000});
    console.log(JSON.stringify({port,initial,deep,frames,heapMiB,wide,errors}));
    assert.deepEqual(errors, []);
    await page.close();
  }
} finally { await browser.close(); }
