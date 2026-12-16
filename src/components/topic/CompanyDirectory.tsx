'use client';

import { useState } from 'react';
import { PinThumb } from '@/components/pin/PinThumb';
import Link from '@/components/ui/Link';
import { useT } from '@/lib/client/i18n';

export type DirectoryCompany = { href: string; name: string; logoUrl: string | null; pins: number };

// The busiest companies get a logo tile; the rest a compact row.
const FEATURED = 36;

const fold = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

// /companies: every company, busiest first, with a name filter. A filtered
// list shows its matches as tiles, however far down they were.
export function CompanyDirectory({ companies }: { companies: DirectoryCompany[] }) {
  const t = useT();
  const [query, setQuery] = useState('');
  const needle = fold(query.trim());
  const matches = needle ? companies.filter((c) => fold(c.name).includes(needle)) : companies;
  const tiles = needle ? matches : matches.slice(0, FEATURED);
  const rows = needle ? [] : matches.slice(FEATURED);
  const logo = (c: DirectoryCompany, className: string) => <PinThumb originalUrl={c.logoUrl} logo title={c.name} className={className} />;

  return (
    <>
      <input
        type="search"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder={t('person.filter')}
        aria-label={t('person.filter')}
        className="mb-6 w-full max-w-sm rounded-full bg-field px-4 py-2 text-sm ring-1 ring-line ring-inset"
      />
      {matches.length ? null : <p className="text-muted">{t('topic.noCompanyMatch')}</p>}
      <ul className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-6">
        {tiles.map((c) => (
          <li key={c.href}>
            <Link href={c.href} prefetch={false} className="surface flex h-full flex-col items-center gap-2 rounded-2xl p-4 text-center transition-colors hover:border-tint/40 hover:no-underline">
              {logo(c, 'size-16 !rounded-xl')}
              <span className="text-sm leading-snug font-semibold text-ink">{c.name}</span>
              <span className="mt-auto text-xs text-subtle tabular-nums">{t('search.pinCount', { count: c.pins })}</span>
            </Link>
          </li>
        ))}
      </ul>
      {rows.length ? (
        <>
          <h2 className="mt-10 mb-3 text-base font-semibold">{t('person.more')}</h2>
          <ul className="grid gap-x-6 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
            {rows.map((c) => (
              <li key={c.href} className="min-w-0 border-b border-line">
                <Link href={c.href} prefetch={false} className="flex items-center gap-2.5 py-2 text-sm hover:no-underline">
                  {logo(c, 'size-7 !rounded-md !p-0.5 text-xs')}
                  <span className="min-w-0 flex-1 truncate text-ink">{c.name}</span>
                  <span className="text-xs text-subtle tabular-nums">{c.pins}</span>
                </Link>
              </li>
            ))}
          </ul>
        </>
      ) : null}
    </>
  );
}
