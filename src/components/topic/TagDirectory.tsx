'use client';

import { useState } from 'react';
import { PinThumb } from '@/components/pin/PinThumb';
import Link from '@/components/ui/Link';
import { useT } from '@/lib/client/i18n';

export type DirectoryTag = { href: string; label: string; pins: number; thumbName: string | null };

const CHIP = 'inline-flex items-center gap-1 rounded-full bg-field px-2.5 py-1 text-xs font-medium text-muted ring-1 ring-line ring-inset hover:bg-raised hover:text-ink hover:no-underline';

const fold = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

// /tags: the busiest categories as picture tiles, then every other category and
// tag as a chip, with one filter over them all.
export function TagDirectory({ categories, tags, pictured }: { categories: DirectoryTag[]; tags: DirectoryTag[]; pictured: number }) {
  const t = useT();
  const [query, setQuery] = useState('');
  const needle = fold(query.trim());
  const match = (list: DirectoryTag[]) => (needle ? list.filter((tag) => fold(tag.label).includes(needle)) : list);
  const found = match(categories);
  const tiles = needle ? [] : found.slice(0, pictured);
  const chips = needle ? found : found.slice(pictured);
  const others = match(tags);

  const chipList = (list: DirectoryTag[]) => (
    <ul className="flex flex-wrap gap-1.5">
      {list.map((tag) => (
        <li key={tag.href}>
          <Link href={tag.href} prefetch={false} className={CHIP}>
            {tag.label}
            <span className="text-subtle tabular-nums">{tag.pins}</span>
          </Link>
        </li>
      ))}
    </ul>
  );

  return (
    <>
      <input
        type="search"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder={t('tagCloud.find')}
        aria-label={t('tagCloud.find')}
        className="mb-6 w-full max-w-sm rounded-full bg-field px-4 py-2 text-sm ring-1 ring-line ring-inset"
      />
      {found.length || others.length ? null : <p className="text-muted">{t('tagCloud.noMatch')}</p>}
      {found.length ? (
        <section className="mb-10">
          <h2 className="mb-3 text-base font-semibold">{t('topic.categories')}</h2>
          {tiles.length ? (
            <ul className="mb-4 grid gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
              {tiles.map((tag) => (
                <li key={tag.href}>
                  <Link href={tag.href} prefetch={false} className="surface flex h-full items-center gap-3 rounded-2xl p-3 transition-colors hover:border-tint/40 hover:no-underline">
                    <PinThumb thumbName={tag.thumbName} title={tag.label} className="h-[63px] w-[94px] !rounded-lg" />
                    <span className="min-w-0">
                      <span className="block font-semibold text-ink">{tag.label}</span>
                      <span className="text-xs text-subtle tabular-nums">{t('search.pinCount', { count: tag.pins })}</span>
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          ) : null}
          {chipList(chips)}
        </section>
      ) : null}
      {others.length ? (
        <section>
          <h2 className="mb-3 text-base font-semibold">{t('topic.tags')}</h2>
          {chipList(others)}
        </section>
      ) : null}
    </>
  );
}
