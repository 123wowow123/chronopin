import { describe, expect, it } from 'vitest';
import { forecastMarketUrl, forecastRowsByMarket, parseMarketUrl, pinMarketRefs, totalMarketVolume, type MarketOdds } from './predictionMarkets';

describe('parseMarketUrl', () => {
  it('reads Polymarket US event links, apart from polymarket.com ones', () => {
    expect(parseMarketUrl('https://polymarket.us/event/usho-midterms-2026-11-03')).toEqual({
      source: 'Polymarket US',
      kind: 'event',
      slug: 'usho-midterms-2026-11-03',
      url: 'https://polymarket.us/event/usho-midterms-2026-11-03',
    });
    expect(parseMarketUrl('https://www.polymarket.us/category/politics')).toBeNull();
    expect(parseMarketUrl('https://polymarket.com/event/balance-of-power-2026-midterms')).toMatchObject({ source: 'Polymarket', kind: 'event' });
  });

  it('keeps the same slug on the two exchanges as two markets', () => {
    const refs = pinMarketRefs({ sourceUrl: 'https://polymarket.com/event/same-slug', references: [{ url: 'https://polymarket.us/event/same-slug' }] });
    expect(refs.map((ref) => ref.source)).toEqual(['Polymarket', 'Polymarket US']);
  });
});

describe('totalMarketVolume', () => {
  it('adds up what the markets report and passes over what they do not', () => {
    expect(totalMarketVolume([{ volume: 1_500 }, {}, { volume: 500 }])).toBe(2_000);
    expect(totalMarketVolume([{}, {}])).toBe(0);
    expect(totalMarketVolume([])).toBe(0);
  });
});

describe('forecastMarketUrl', () => {
  const market = (slug: string, labels: string[], closed = false): MarketOdds => ({
    source: 'Polymarket',
    url: `https://polymarket.com/event/${slug}`,
    title: slug,
    outcomes: labels.map((label) => ({ label, probability: 0.5 })),
    closed,
    fetchedAt: '2026-11-28T00:00:00Z',
  });
  const rows = (...labels: string[]) => labels.map((label) => ({ label }));
  const ceasefire = market('ceasefire', ['December 31, 2027', 'March 31, 2027', 'December 31']);
  const deal = market('deal', ['December 31, 2027', 'June 30, 2027']);
  const source = 'https://www.polymarket.com/event/ceasefire';

  it('keeps a shared label on the pin’s own market', () => {
    expect(forecastMarketUrl(source, [deal, ceasefire], rows('December 31, 2027', 'December 31'))).toBe(ceasefire.url);
  });

  it('does not move the rows to another market when the own one is closed or unread', () => {
    const closed = { ...ceasefire, closed: true };
    expect(forecastMarketUrl(source, [closed, deal], rows('December 31, 2027', 'December 31'))).toBe(closed.url);
    expect(forecastMarketUrl(source, [deal], rows('December 31, 2027', 'March 31, 2027', 'December 31'))).toBeUndefined();
  });

  it('uses a referenced market when the rows are its and not the own market’s', () => {
    const ladder = market('ladder', ['Above $100', 'Above $110']);
    expect(forecastMarketUrl(source, [ceasefire, ladder], rows('Above $100', 'Above $110'))).toBe(ladder.url);
  });

  it('shows a row that names its market there, and the rest on the own one', () => {
    const named = [
      { label: 'December 31, 2027' },
      { label: 'December 31, 2027', market: 'https://www.polymarket.com/event/deal' },
    ];
    const byUrl = forecastRowsByMarket(source, [ceasefire, deal], named);
    expect(byUrl.get(ceasefire.url)).toEqual([named[0]]);
    expect(byUrl.get(deal.url)).toEqual([named[1]]);
  });

  it('has no market without rows', () => {
    expect(forecastMarketUrl(source, [ceasefire], [])).toBeUndefined();
  });
});

