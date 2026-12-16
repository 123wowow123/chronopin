import type { NextRequest } from 'next/server';
import { HIGH_VOLUME_SYMBOLS } from '@/lib/highVolume';
import { normalizeSymbol } from '@/lib/stocks';
import { stockSearchInterest } from '@/server/googleTrends';
import { HttpError, json, route } from '@/server/http';

// Google search interest in each ticker ("NVDA stock") over the last 3 days, hourly,
// 0-100 against the week's peak; a ticker Google gave nothing for is null.
// GET /api/trades/search-interest?symbols=NVDA,T
export const GET = route(async (request: NextRequest) => {
  const symbols = [...new Set((request.nextUrl.searchParams.get('symbols') ?? '').split(',').map(normalizeSymbol).filter((s) => s !== null))];
  if (!symbols.length || symbols.length > HIGH_VOLUME_SYMBOLS) {
    throw new HttpError(400, `symbols takes 1 to ${HIGH_VOLUME_SYMBOLS} tickers`);
  }
  const read = await Promise.all(symbols.map((symbol) => stockSearchInterest(symbol)));
  return json({ series: Object.fromEntries(symbols.map((symbol, i) => [symbol, read[i]])) });
});
