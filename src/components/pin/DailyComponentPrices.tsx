import { cacheLife, cacheTag } from 'next/cache';
import type { ComponentProps } from 'react';
import { componentTrends, feedKeys, feeds, retailSlug } from '@/lib/componentPrices';
import type { ForecastLine } from '@/lib/industryForecast';
import * as db from '@/server/db';
import { TAGS } from '@/server/services/cache';
import { ComponentPrices } from './ComponentPrices';

async function historyFor(slugs: string[]) {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.industryForecasts);
  const rows = await db.query<{snapshot: ForecastLine[]}>(
    'SELECT snapshot FROM "IndustryForecast" WHERE slug = ANY($1::text[])', [slugs]);
  return rows.flatMap(row => row.snapshot);
}

export async function DailyComponentPrices(props: ComponentProps<typeof ComponentPrices>) {
  const trends = componentTrends(props.title, props.description);
  if (!trends.length) return null;
  const slugs = feedKeys.filter(k => trends.some(t => feeds[k].names.includes(t.name))).map(retailSlug);
  return <ComponentPrices {...props} history={await historyFor(slugs)} />;
}
