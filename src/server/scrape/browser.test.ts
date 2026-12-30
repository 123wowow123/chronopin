import { once } from 'node:events';
import http from 'node:http';
import net from 'node:net';
import { expect, it, vi } from 'vitest';
import { readPage } from '../eventInfo';
import { noBrowser, withBrowser, withPage } from './browser';
import { IN_PAGE_META, type PageMetadata } from './inPage';

// Only the fixture host resolves. The proxy's outbound connection is replaced
// with a local socket below, so no external sites participate in these tests.
vi.mock('node:dns/promises', () => ({
  default: { lookup: async (host: string) => host === 'fixture.example' ? [{ address: '8.8.8.8' }] : [] },
}));

it('does not launch a browser in a batch job or for an invalid page', async () => {
  const read = vi.fn();
  await expect(noBrowser.run(true, () => withBrowser(read))).rejects.toThrow('not launched');
  await expect(withPage('file:///test.html', { timeout: 1000 }, read)).rejects.toThrow();
  expect(read).not.toHaveBeenCalled();
});

it.runIf(process.env.CHROMIUM_PATH)('renders scripts in isolated contexts and filters every redirect', async () => {
  const paths: string[] = [];
  const site = http.createServer((req, res) => {
    paths.push(req.url || '');
    if (req.url === '/redirect') return res.writeHead(302, { location: '/event' }).end();
    if (req.url === '/private') return res.writeHead(302, { location: privateUrl }).end();
    res.writeHead(200, { 'content-type': 'text/html' }).end(`
      <title>Event</title>
      <script type="application/ld+json">{"@type":"Event","name":"Launch"}</script>
      <main></main><script>document.querySelector('main').textContent = 'Rendered';</script>
      <a href="/tickets">Get tickets</a>
      <img src="${privateUrl}">
    `);
  });
  site.listen(0, '127.0.0.1');
  await once(site, 'listening');
  const port = (site.address() as net.AddressInfo).port;
  const privateUrl = 'http://127.0.0.1:' + port + '/never';
  const dial = vi.spyOn(net, 'connect').mockImplementation(() => net.createConnection({ host: '127.0.0.1', port }));
  const base = 'http://fixture.example';
  try {
    await withBrowser(async browser => {
      const options = { browser, timeout: 5000 };
      const read = await withPage(base + '/event', { ...options, stayOnPage: true }, async page => {
        await page.evaluate(() => { document.cookie = 'session=test'; });
        return {
          metadata: await page.evaluate<PageMetadata>(IN_PAGE_META),
          text: await page.locator('main').innerText(),
          size: page.viewportSize(),
        };
      });
      expect(read).toMatchObject({
        metadata: { title: 'Event', jsonLd: [{ '@type': 'Event', name: 'Launch' }] },
        text: 'Rendered',
        size: { width: 1280, height: 1200 },
      });
      const redirected = await withPage(base + '/redirect', options, async page => ({
        title: await page.title(),
        cookies: await page.context().cookies(),
      }));
      expect(redirected).toEqual({ title: 'Event', cookies: [] });
      const event = await readPage(browser, base + '/event', {
        id: 1, title: 'Launch', utcStartDateTime: '2026-12-31T19:00:00Z',
        utcEndDateTime: null, sourceUrl: base + '/event', allDay: false, address: null, references: [],
      });
      expect(event?.text).toContain('Rendered');
      expect(event?.ticketLinks).toEqual([{ text: 'Get tickets', href: base + '/tickets' }]);
      const count = paths.filter(path => path === '/event').length;
      const callback = vi.fn();
      await expect(withPage(base + '/redirect', { ...options, stayOnPage: true }, callback)).rejects.toThrow();
      expect(callback).not.toHaveBeenCalled();
      expect(paths.filter(path => path === '/event')).toHaveLength(count);

      await expect(withPage(base + '/private', options, callback)).rejects.toThrow();
      expect(paths).toContain('/private');
      expect(paths).not.toContain('/never');
      await expect(withPage(base + '/event', options, async () => { throw new Error('read failed'); })).rejects.toThrow('read failed');
      expect(browser.contexts()).toHaveLength(0);
    });
  } finally {
    dial.mockRestore();
    site.closeAllConnections();
    site.close();
  }
});
