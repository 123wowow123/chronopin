import { withPage } from './browser';

// Maps keeps loading background data. Wait for the actual English label
// the caller needs before reading the panel.
export async function readMapPanel(placeId: string, field: 'rating' | 'busyness') {
  const url = 'https://www.google.com/maps/place/?q=place_id:' + encodeURIComponent(placeId) + '&hl=en&gl=us';
  const timeout = field === 'rating' ? 45_000 : 30_000;
  return withPage(url, { timeout, waitUntil: 'domcontentloaded' }, async page => {
    const label = field === 'rating' ? 'stars' : 'busy';
    await page.locator(`[aria-label*="${label}" i]`).first().waitFor({
      state: 'attached',
      timeout: field === 'rating' ? 20_000 : 8_000,
    }).catch(err => {
      // Unrated places and places without a live estimate still have useful text.
      if (err.name !== 'TimeoutError') throw err;
    });
    return page.evaluate(() => ({
      labels: Array.from(document.querySelectorAll('[aria-label]'), el => el.getAttribute('aria-label') || '').filter(Boolean),
      text: document.body?.innerText || '',
      heading: document.querySelector('h1')?.textContent || null,
    }));
  });
}
