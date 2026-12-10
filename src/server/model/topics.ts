import * as db from '../db';
import { clearsBar } from './pins';

// Tags and companies as subjects of their own: what the /tag and /company
// landing pages list and show. Every query keeps to live pins the timeline
// would show - minConfidence is its floor (null for none) - so a page never
// counts a pin it does not list.

const SHOWN = `"p"."utcDeletedDateTime" IS NULL AND ${clearsBar('p', '$1')}`;

// How many pins of a subject start from now on and in all, and the ids of
// the soonest upcoming ones and the latest past ones.
export type TopicPinIds = { upcomingIds: number[]; pastIds: number[]; upcoming: number; total: number };

// The tag and company counts are the heaviest reads on the site (PinTagView is
// a union over PinTag and PinAward, ~2s on the VM under load) and the proxy,
// the sitemap and every /tag and /company page ask for them: the promise is
// kept on globalThis for a few minutes, so concurrent askers share one query
// (a cold `use cache` of many pages at once used to start one each). A failed
// load is not kept.
const MEMO_MS = 5 * 60_000;
function memo<T>(name: string, minConfidence: number | null, load: () => Promise<T>): Promise<T> {
  const g = globalThis as unknown as { __chronopinTopicMemo?: Map<string, { value: Promise<T>; expires: number }> };
  const cache = (g.__chronopinTopicMemo ??= new Map());
  const key = `${name}:${minConfidence}`;
  const hit = cache.get(key);
  if (hit && hit.expires > Date.now()) return hit.value;
  const entry = { value: load(), expires: Date.now() + MEMO_MS };
  cache.set(key, entry);
  entry.value.catch(() => {
    if (cache.get(key) === entry) cache.delete(key);
  });
  return entry.value;
}

export default class Topics {
  // Every tag on a shown pin with how many it is on, the synthetic Thread
  // tag (kind 'reserved') aside: it says how a pin sits, not what it is about.
  static tags(minConfidence: number | null) {
    return memo('tags', minConfidence, () => Topics.loadTags(minConfidence));
  }

  private static loadTags(minConfidence: number | null) {
    return db.query<{ name: string; kind: string; pins: number }>(
      `
      SELECT "tg"."name"::text AS "name", min("tg"."kind") AS "kind", count(*)::int AS "pins"
      FROM "PinTagView" AS "tg"
        JOIN "Pin" AS "p" ON "p"."id" = "tg"."pinId"
      WHERE "tg"."kind" <> 'reserved' AND ${SHOWN}
      GROUP BY "tg"."name"`,
      [minConfidence],
    );
  }

  // A picture for each of a few tags: the thumb of one of its latest shown pins,
  // a different one per tag.
  static async tagPictures(names: string[], minConfidence: number | null) {
    const rows = await db.query<{ name: string; thumbName: string }>(
      `
      SELECT "n"."name", "pic"."thumbName"
      FROM unnest($2::text[]) WITH ORDINALITY AS "n"("name", "at")
        CROSS JOIN LATERAL (
          SELECT "m"."thumbName", "p"."utcStartDateTime" AS "start"
          FROM "PinTagView" AS "tg"
            JOIN "Pin" AS "p" ON "p"."id" = "tg"."pinId"
            JOIN "PinMedium" AS "pm" ON "pm"."pinId" = "p"."id" AND "pm"."utcDeletedDateTime" IS NULL
            JOIN "Medium" AS "m" ON "m"."id" = "pm"."mediumId"
          WHERE "tg"."name" = "n"."name"::citext AND "m"."thumbName" IS NOT NULL
            AND "p"."utcStartDateTime" <= now() AND ${SHOWN}
          ORDER BY "p"."utcStartDateTime" DESC, "p"."id" DESC, "pm"."weight" DESC, "pm"."id"
          LIMIT 24
        ) AS "pic"
      ORDER BY "n"."at", "pic"."start" DESC`,
      [minConfidence, names],
    );
    const picked = new Map<string, string>();
    const used = new Set<string>();
    for (const { name, thumbName } of rows) {
      if (picked.has(name) || used.has(thumbName)) continue;
      picked.set(name, thumbName);
      used.add(thumbName);
    }
    return picked;
  }

  static companies(minConfidence: number | null) {
    return memo('companies', minConfidence, () => Topics.loadCompanies(minConfidence));
  }

  private static loadCompanies(minConfidence: number | null) {
    return db.query<{ id: number; name: string; logoUrl: string | null; pins: number }>(
      `
      SELECT "c"."id", "c"."name"::text AS "name", NULLIF("c"."logoUrl", '') AS "logoUrl", count(*)::int AS "pins"
      FROM "Company" AS "c"
        JOIN "Pin" AS "p" ON "p"."companyId" = "c"."id"
      WHERE ${SHOWN}
      GROUP BY "c"."id"`,
      [minConfidence],
    );
  }

  static tagPinIds(name: string, now: Date, limits: { upcoming: number; past: number }, minConfidence: number | null) {
    return pinIds(`EXISTS (SELECT 1 FROM "PinTagView" AS "tg" WHERE "tg"."pinId" = "p"."id" AND "tg"."name" = $2::citext)`, name, now, limits, minConfidence);
  }

  // The shown pins that start on a calendar day (UTC, "10-30") in any earlier
  // year, newest first: the ids and each one's start for grouping by year.
  static onThisDayIds(monthDay: string, before: Date, minConfidence: number | null) {
    return db.query<{ id: number; start: string }>(
      `
      SELECT "p"."id", "p"."utcStartDateTime" AS "start"
      FROM "Pin" AS "p"
      WHERE to_char("p"."utcStartDateTime" AT TIME ZONE 'UTC', 'MM-DD') = $2 AND "p"."utcStartDateTime" < $3::timestamptz AND ${SHOWN}
      ORDER BY "p"."utcStartDateTime" DESC, "p"."id"`,
      [minConfidence, monthDay, before],
    );
  }

  static companyPinIds(companyId: number, now: Date, limits: { upcoming: number; past: number }, minConfidence: number | null) {
    return pinIds(`"p"."companyId" = $2::integer`, companyId, now, limits, minConfidence);
  }
}

async function pinIds(
  match: string,
  value: string | number,
  now: Date,
  { upcoming, past }: { upcoming: number; past: number },
  minConfidence: number | null,
): Promise<TopicPinIds> {
  const rows = await db.query<{ id: number; startsLater: boolean }>(
    `
    SELECT "p"."id", "p"."utcStartDateTime" >= $3::timestamptz AS "startsLater"
    FROM "Pin" AS "p"
    WHERE ${match} AND ${SHOWN}
    ORDER BY "p"."utcStartDateTime", "p"."id"`,
    [minConfidence, value, now],
  );
  const later = rows.filter((r) => r.startsLater);
  const before = rows.filter((r) => !r.startsLater);
  return {
    upcomingIds: later.slice(0, upcoming).map((r) => r.id),
    pastIds: before.slice(-past).reverse().map((r) => r.id),
    upcoming: later.length,
    total: rows.length,
  };
}
