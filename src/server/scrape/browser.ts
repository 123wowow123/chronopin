import { AsyncLocalStorage } from 'node:async_hooks';
import type { Browser, Page } from 'playwright-core';
import { parseSafePublicUrl } from '../util/safeUrl';
import { startBrowserProxy } from './browserProxy';

// Batch pin saves must never start Chromium on the small production VM.
export const noBrowser = new AsyncLocalStorage<boolean>();

export async function withBrowser<T>(run: (browser: Browser) => Promise<T>): Promise<T> {
  if (noBrowser.getStore()) throw new Error('A browser is not launched for this request');
  if (process.getuid?.() === 0) throw new Error('Chromium requires a non-root user');
  const { chromium } = await import('playwright-core');
  const proxy = await startBrowserProxy();
  try {
    const browser = await chromium.launch({
      executablePath: process.env.CHROMIUM_PATH || undefined,
      chromiumSandbox: true,
      // The renderer has no use for database credentials or API keys.
      env: Object.fromEntries(['HOME', 'PATH', 'TMPDIR', 'LANG', 'SystemRoot', 'USERPROFILE', 'TEMP'].flatMap(key =>
        process.env[key] ? [[key, process.env[key]]] : [],
      )),
      // Remove Chromium's implicit loopback bypass. Redirects and subframes
      // must also connect through the public-address filter.
      proxy: { server: proxy.server, bypass: '<-loopback>' },
      args: ['--disable-quic', '--force-webrtc-ip-handling-policy=disable_non_proxied_udp'],
    });
    try {
      return await run(browser);
    } finally {
      // Playwright bounds graceful shutdown and kills a stuck local browser.
      await browser.close().catch(() => undefined);
    }
  } finally {
    await proxy.close();
  }
}

// Pin creation reads the submitted page, allowing an HTTP to HTTPS upgrade.
// Playwright's page.route sees only the first request in a redirect chain.
// Chromium's document interception sees each hop without buffering responses.
async function pinDocument(page: Page, target: URL) {
  const session = await page.context().newCDPSession(page);
  const { frameTree } = await session.send('Page.getFrameTree');
  const original = new URL(target);
  original.hash = '';
  const secure = new URL(original);
  secure.protocol = 'https:';
  session.on('Fetch.requestPaused', ({ requestId, request, frameId }) => {
    const href = request.url.split('#', 1)[0];
    const allow = frameId !== frameTree.frame.id || href === original.href || href === secure.href;
    const reply = allow
      ? session.send('Fetch.continueRequest', { requestId })
      : session.send('Fetch.failRequest', { requestId, errorReason: 'AccessDenied' });
    // A navigation can be cancelled while the context is being closed.
    void reply.catch(() => undefined);
  });
  await session.send('Fetch.enable', { patterns: [{ resourceType: 'Document', requestStage: 'Request' }] });
}

type PageOptions = {
  browser?: Browser;
  timeout: number;
  stayOnPage?: boolean;
  waitUntil?: 'domcontentloaded' | 'load';
  allowPartial?: boolean;
};

export async function withPage<T>(url: string, options: PageOptions, read: (page: Page) => Promise<T>): Promise<T> {
  const target = parseSafePublicUrl(url);
  const visit = async (browser: Browser) => {
    const context = await browser.newContext({
      viewport: { width: 1280, height: 1200 },
      locale: 'en-US',
      acceptDownloads: false,
      serviceWorkers: 'block',
    });
    try {
      await context.routeWebSocket(/.*/, socket => socket.close());
      const page = await context.newPage();
      context.on('page', popup => void popup.close().catch(() => undefined));
      if (options.stayOnPage) await pinDocument(page, target);
      try {
        await page.goto(target.href, { timeout: options.timeout, waitUntil: options.waitUntil });
      } catch (err) {
        // A slow page can already contain enough text to use.
        if (!options.allowPartial || !(err instanceof Error) || err.name !== 'TimeoutError') throw err;
      }
      // A failed navigation must not turn a blank page into a successful scrape.
      parseSafePublicUrl(page.url());
      return await read(page);
    } finally {
      await context.close().catch(() => undefined);
    }
  };
  return options.browser ? visit(options.browser) : withBrowser(visit);
}
