import { cacheLife, cacheTag } from 'next/cache';
import Link from '@/components/ui/Link';
import { componentTrends } from '@/lib/componentPrices';
import { pinPath } from '@/lib/seo';
import * as db from '@/server/db';
import { TAGS } from '@/server/services/cache';

// Resolve links against live pins in this environment. IDs differ between hosts.
async function chartPins() {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.timeline);
  const rows = await db.query<{id: number; title: string; description: string | null}>(`
    SELECT id, title, description FROM "Pin"
    WHERE "utcDeletedDateTime" IS NULL
      AND (title || ' ' || COALESCE(description, '')) ~* '(RTX|RX[ -]?9|14900K|14700K|285K|270K|5800X3D|DDR[45]|RAM |SSD|NVMe|solid[- ]state)'
    ORDER BY id DESC`);
  return rows.flatMap(p => {
    const charts = componentTrends(p.title, p.description ?? undefined);
    return charts.length ? [{ id: p.id, title: p.title, href: pinPath(p) + '#component-prices',
      names: charts.map(c => c.name).join(', ') }] : [];
  });
}

export async function PriceLinks({ current, label }: { current: number; label: string }) {
  const others = (await chartPins()).filter(p => p.id !== current);
  if (!others.length) return null;
  return (
    <details className="border-t border-line pt-2 text-xs">
      <summary className="cursor-pointer font-semibold">{label} ({others.length})</summary>
      <ul className="mt-2 grid max-h-64 gap-2 overflow-auto">
        {others.map(p => <li key={p.id}><Link className="text-link" href={p.href}>
          <bdi className="font-semibold">{p.names}</bdi> · <bdi>{p.title}</bdi>
        </Link></li>)}
      </ul>
    </details>
  );
}
