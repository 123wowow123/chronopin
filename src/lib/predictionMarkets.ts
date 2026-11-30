// Prediction markets a pin cites (Kalshi, Polymarket, Polymarket US): which links point at
// one, and the odds shape GET /api/pins/:id/odds answers with.

export type MarketSource = 'Kalshi' | 'Polymarket' | 'Polymarket US';

// What a link names: a Kalshi event or series ticker (uppercase, as the API
// wants it), a Polymarket event or market slug, or a Polymarket US event slug.
// Polymarket US (polymarket.us) is its own exchange, with its own markets and
// slugs, not polymarket.com's.
export type MarketRef =
  | { source: 'Kalshi'; kind: 'event' | 'series'; ticker: string; url: string }
  | { source: 'Polymarket'; kind: 'event' | 'market'; slug: string; url: string }
  | { source: 'Polymarket US'; kind: 'event'; slug: string; url: string };

export type MarketOutcome = {
  label: string;
  // The market's chance for this outcome, 0-1.
  probability: number | null;
  // The dollars traded on this outcome's own market, where the exchange says
  // (never for the two sides of a single yes/no market, which would count the
  // same money twice).
  volume?: number;
  // Which price history is this outcome's, for its trend (GET /api/pins/:id/trend).
  history?: string;
  // The lowest and highest chance (0-1) this outcome has traded at (before it
  // settled, for a resolved market; so far, for an open one).
  range?: { low: number; high: number };
  // A picture of the outcome (the contestant or candidate), where the exchange has one.
  image?: string;
  // Who is pictured and where the picture is from, for a curated picture.
  person?: string;
  // 'person' crops a face; 'logo' and 'cover' are shown whole on a tile.
  photoKind?: 'person' | 'logo' | 'cover';
  credit?: string;
};

// A market's leading outcome over the past week: [unix seconds, chance 0-1].
export type MarketTrend = { source: MarketSource; title: string; label: string; points: [number, number][] };

export type MarketOdds = {
  source: MarketSource;
  url: string;
  title: string;
  outcomes: MarketOutcome[];
  // The dollars traded on the market. Polymarket reports this; Kalshi's is
  // its contracts at their last price, an estimate; Polymarket US publishes
  // none, so it is undefined there.
  volume?: number;
  closeTime?: string;
  closed: boolean;
  // When the server read the market.
  fetchedAt: string;
};

// kalshi.com/markets/{series}/{slug}/{event}, or a shorter link to the series.
// polymarket.com/[locale/]event/{slug}[/{market}] or /market/{slug}.
// polymarket.us/event/{slug} (its only market pages).
export function parseMarketUrl(raw: string | null | undefined): MarketRef | null {
  let url: URL;
  try {
    url = new URL((raw || '').trim());
  } catch {
    return null;
  }
  const host = url.hostname.replace(/^www\./, '');
  const parts = url.pathname.split('/').filter(Boolean).map(decodeURIComponent);

  if (host === 'kalshi.com') {
    if (parts[0] !== 'markets' || !parts[1]) return null;
    return parts[3]
      ? { source: 'Kalshi', kind: 'event', ticker: parts[3].toUpperCase(), url: url.href }
      : { source: 'Kalshi', kind: 'series', ticker: parts[1].toUpperCase(), url: url.href };
  }

  if (host === 'polymarket.com') {
    const at = parts.findIndex((p) => p === 'event' || p === 'market');
    if (at === -1 || !parts[at + 1]) return null;
    if (parts[at] === 'market') return { source: 'Polymarket', kind: 'market', slug: parts[at + 1], url: url.href };
    return parts[at + 2]
      ? { source: 'Polymarket', kind: 'market', slug: parts[at + 2], url: url.href }
      : { source: 'Polymarket', kind: 'event', slug: parts[at + 1], url: url.href };
  }

  if (host === 'polymarket.us') {
    if (parts[0] !== 'event' || !parts[1]) return null;
    return { source: 'Polymarket US', kind: 'event', slug: parts[1], url: url.href };
  }

  return null;
}

// The money on the markets a pin cites, in dollars: shown on the pin page
// beside each market, and kept on the pin ("marketVolume", schema 0053) for
// its timeline weight (lib/bagSample.ts). Markets that report no volume count
// as nothing, so a pin citing only those stays at zero.
export function totalMarketVolume(markets: { volume?: number }[]): number {
  return markets.reduce((sum, market) => sum + Math.max(0, market.volume ?? 0), 0);
}

// The key a market is known by, the same for any link to it.
export function marketRefKey(ref: MarketRef): string {
  return ref.source === 'Kalshi' ? `k:${ref.ticker}` : ref.source === 'Polymarket' ? `p:${ref.slug}` : `u:${ref.slug}`;
}

// The one market whose rows Chronopin's per-row chances (PinForecast.outcomes)
// belong to, by its url. Rows are matched by label and markets share labels
// ("December 31, 2027"), so only one panel may show them: the pin's own
// (sourceUrl) market, or when none of the rows are its, an open market holding
// most of them (pin 1985, whose ladder is a referenced market).
export function forecastMarketUrl(sourceUrl: string | null | undefined, markets: MarketOdds[], rows: { label: string }[]): string | undefined {
  if (!rows.length) return undefined;
  const labels = new Set(rows.map((r) => r.label));
  const matches = (m: MarketOdds) => m.outcomes.filter((o) => labels.has(o.label)).length;
  const source = parseMarketUrl(sourceUrl);
  const own = source && markets.find((m) => {
    const ref = parseMarketUrl(m.url);
    return ref && marketRefKey(ref) === marketRefKey(source);
  });
  if (own && matches(own)) return own.url;
  const [best] = markets
    .filter((m) => !m.closed && matches(m) * 2 > labels.size)
    .sort((a, b) => matches(b) - matches(a));
  return best?.url;
}

// Chronopin's rows for each market panel, by the panel's url. A row naming its
// market (`market`, any link to it) shows there; the rest go to one panel only
// (forecastMarketUrl).
export function forecastRowsByMarket<Row extends { label: string; market?: string }>(sourceUrl: string | null | undefined, markets: MarketOdds[], rows: Row[]): Map<string, Row[]> {
  const key = (url: string | undefined) => {
    const ref = parseMarketUrl(url);
    return ref ? marketRefKey(ref) : null;
  };
  const unnamed = rows.filter((r) => !r.market);
  const home = forecastMarketUrl(sourceUrl, markets, unnamed);
  const byUrl = new Map<string, Row[]>();
  for (const m of markets) {
    const own = rows.filter((r) => r.market && key(r.market) === key(m.url));
    const shown = m.url === home ? [...unnamed, ...own] : own;
    if (shown.length) byUrl.set(m.url, shown);
  }
  return byUrl;
}

// Each distinct market a pin links to, from its source and its references.
export function pinMarketRefs(pin: { sourceUrl?: string | null; references?: { url?: string | null }[] | null }): MarketRef[] {
  const seen = new Set<string>();
  const refs: MarketRef[] = [];
  for (const link of [pin.sourceUrl, ...(pin.references ?? []).map((r) => r.url)]) {
    const ref = parseMarketUrl(link);
    if (!ref) continue;
    const key = marketRefKey(ref);
    if (!seen.has(key)) {
      seen.add(key);
      refs.push(ref);
    }
  }
  return refs;
}
