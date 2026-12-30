// Offline image check for the same sandbox and outbound proxy the scraper uses.
// Run through Docker/check-browser.sh on the finished app and tools images.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { withBrowser } from '../src/server/scrape/browser';

async function check() {
  assert.notEqual(process.getuid?.(), 0);
  const status = readFileSync('/proc/self/status', 'utf8');
  assert.match(status, /^CapBnd:\s+0+$/m);
  assert.match(status, /^NoNewPrivs:\s+1$/m);

  await withBrowser(async browser => {
    const page = await browser.newPage();
    await page.goto('chrome://sandbox/');
    const sandbox = await page.locator('body').innerText();
    assert.match(sandbox, /Layer 1 Sandbox\s+Namespace/);
    assert.match(sandbox, /PID namespaces\s+Yes/);
    assert.match(sandbox, /Network namespaces\s+Yes/);
    assert.match(sandbox, /Seccomp-BPF sandbox\s+Yes/);

    await page.goto('about:blank');
    await page.setContent('<main></main><script>document.querySelector("main").textContent = "ready"</script>');
    assert.equal(await page.locator('main').innerText(), 'ready');

    // The packaged proxy answers 403 even when no server is listening there.
    const forbidden = 'http://127.0.0.1:8123/';
    const [response] = await Promise.all([
      page.waitForResponse(forbidden, { timeout: 5000 }),
      page.goto(forbidden).catch(error => {
        // Chromium treats an empty 403 document as a navigation error.
        if (!error.message.includes('ERR_HTTP_RESPONSE_CODE_FAILURE')) throw error;
      }),
    ]);
    assert.equal(response.status(), 403);
  });
  console.log('Verified Chromium namespaces, seccomp, page rendering and proxy isolation.');
}

check().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
