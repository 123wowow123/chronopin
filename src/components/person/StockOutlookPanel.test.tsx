import { expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { createTranslator } from '@/lib/i18n/translate';
import en from '@/lib/i18n/messages/en';
import { StockOutlookPanel } from './StockOutlookPanel';

vi.mock('@/components/ui/Link', () => ({ default: 'a' }));
vi.mock('@/lib/client/i18n', () => ({ useT: () => createTranslator(en, 'en'), useIntlLocale: () => 'en-US' }));
vi.mock('@/lib/client/tickerHover', () => ({ useHoveredTicker: () => null, tickerHoverProps: () => ({}), TICKER_BASE: '', TICKER_LIT: '' }));
vi.mock('./SearchInterest', () => ({ useSearchInterest: () => ({}) }));
vi.mock('react', async (original) => ({
  ...await original<typeof import('react')>(),
  useState: () => [[{
    symbol: 'NKE', side: 'bearish', evidence: [], generatedAt: '2026-12-28T15:33:51Z',
    week: { predicted: -2, latestPredicted: -0.5, actual: 0.013, predictedAt: '2026-12-25T15:00:00Z', updatedAt: '2026-12-28T15:33:53Z' },
  }], () => {}],
}));

it('shows the updated fractional prediction without hovering and preserves the original', () => {
  const text = renderToStaticMarkup(<StockOutlookPanel />).replace(/<[^>]+>/g, '');
  expect(text).toContain('-2% / +1.3%');
  expect(text).toMatch(/Updated prediction .*: -0\.5%/);
});
