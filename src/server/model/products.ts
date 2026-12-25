import * as db from '../db';
import { pinConfidenceOf } from './pins';

// The product pins the /products landing page shelves: live pins the timeline
// would show (minConfidence is its floor, null for none) that name one
// purchasable product (Pin.productName, 0085) and carry one of a shelf's
// category or tag. A film, a restaurant or a festival also has a productName
// (the event's own name), so those tags are left out. A pin with a stored listing (a Merchant row, found or checked
// by a curator or the scrape) goes first, then one with a curated line
// (ProductBlurb: the top rated, award winners), then the newest. One year per
// shelf: this year's products (released so far or still to come before the year
// ends) once one of them is out, and last year's until then, so the page is not
// left empty in January. A shelf with nothing from last year shows this year's.
const NOT_GOODS = ['Restaurant', 'Restaurant Opening', 'Top Restaurants', 'Movie', 'Festival', 'Conference'];

export type ProductBlurb = { blurb: string; rating: { score: number; max: number; source: string; url: string | null } | null };

export default class Products {
  // With a year, that year's products only (the page's year tabs).
  static async shelfIds(category: string, limit: number, minConfidence: number | null, exclude: number[] = [], year: number | null = null): Promise<number[]> {
    // One pin per product: a launch has a pin for each stage (announced, on
    // sale), and the one with a stored listing, then the newest, stands for it.
    const rows = await db.query<{ id: number }>(
      `
      WITH "candidate" AS (
        SELECT "p"."id", "p"."productName", "p"."utcStartDateTime",
          EXISTS (SELECT 1 FROM "Merchant" AS "m" WHERE "m"."pinId" = "p"."id") AS "listed",
          EXISTS (SELECT 1 FROM "ProductBlurb" AS "b" WHERE "b"."pinId" = "p"."id") AS "blurbed"
        FROM "Pin" AS "p"
        WHERE "p"."utcDeletedDateTime" IS NULL
          AND ($2::integer IS NULL OR COALESCE(${pinConfidenceOf('p')}, $2) >= $2)
          AND nullif("p"."productName", '') IS NOT NULL
          AND "p"."utcStartDateTime" >= COALESCE(make_timestamptz($6::integer, 1, 1, 0, 0, 0, 'UTC'), date_trunc('year', now()) - interval '1 year')
          AND "p"."utcStartDateTime" < COALESCE(make_timestamptz($6::integer + 1, 1, 1, 0, 0, 0, 'UTC'), date_trunc('year', now()) + interval '1 year')
          AND EXISTS (SELECT 1 FROM "PinTagView" AS "c" WHERE "c"."pinId" = "p"."id" AND "c"."kind" <> 'reserved' AND "c"."name" = $1::citext)
          AND NOT EXISTS (SELECT 1 FROM "PinTagView" AS "x" WHERE "x"."pinId" = "p"."id" AND "x"."name" = ANY($4::citext[]))
          AND "p"."id" <> ALL($5::integer[])
      ), "shown" AS (
        SELECT CASE
          WHEN $6::integer IS NOT NULL THEN make_timestamptz($6::integer, 1, 1, 0, 0, 0, 'UTC')
          WHEN EXISTS (SELECT 1 FROM "candidate" WHERE "utcStartDateTime" >= date_trunc('year', now()) AND "utcStartDateTime" <= now())
            OR NOT EXISTS (SELECT 1 FROM "candidate" WHERE "utcStartDateTime" < date_trunc('year', now()))
          THEN date_trunc('year', now())
          ELSE date_trunc('year', now()) - interval '1 year'
        END AS "from"
      )
      SELECT "id" FROM (
        SELECT DISTINCT ON (lower("productName")) "id", "utcStartDateTime", "listed", "blurbed"
        FROM "candidate", "shown"
        WHERE "utcStartDateTime" >= "shown"."from" AND "utcStartDateTime" < "shown"."from" + interval '1 year'
        ORDER BY lower("productName"), "blurbed" DESC, "listed" DESC, "utcStartDateTime" DESC, "id" DESC
      ) AS "one"
      ORDER BY "blurbed" DESC, "listed" DESC, "utcStartDateTime" DESC, "id" DESC
      LIMIT $3::integer`,
      [category, minConfidence, limit, NOT_GOODS, exclude, year],
    );
    return rows.map((r) => r.id);
  }

  // The years the page can show a tab for, newest first: those with at least
  // `min` released products on the shelves.
  static async years(categories: string[], minConfidence: number | null, min: number, limit: number): Promise<number[]> {
    const rows = await db.query<{ year: number }>(
      `
      SELECT extract(year FROM "p"."utcStartDateTime" AT TIME ZONE 'UTC')::integer AS "year"
      FROM "Pin" AS "p"
      WHERE "p"."utcDeletedDateTime" IS NULL
        AND ($2::integer IS NULL OR COALESCE(${pinConfidenceOf('p')}, $2) >= $2)
        AND nullif("p"."productName", '') IS NOT NULL
        AND "p"."utcStartDateTime" <= now()
        AND EXISTS (SELECT 1 FROM "PinTagView" AS "c" WHERE "c"."pinId" = "p"."id" AND "c"."kind" <> 'reserved' AND "c"."name" = ANY($1::citext[]))
        AND NOT EXISTS (SELECT 1 FROM "PinTagView" AS "x" WHERE "x"."pinId" = "p"."id" AND "x"."name" = ANY($3::citext[]))
      GROUP BY 1 HAVING count(DISTINCT lower("p"."productName")) >= $4::integer
      ORDER BY 1 DESC LIMIT $5::integer`,
      [categories, minConfidence, NOT_GOODS, min, limit],
    );
    return rows.map((r) => r.year);
  }

  // pinId -> the pin's "why it is good" line (ProductBlurb, 0142), for those that have one.
  static async blurbs(ids: number[]): Promise<Map<number, ProductBlurb>> {
    if (!ids.length) return new Map();
    const rows = await db.query<{ pinId: number; blurb: string; score: string | null; max: string | null; source: string | null; url: string | null }>(
      `SELECT "pinId", "blurb", "ratingScore" AS "score", "ratingMax" AS "max", "ratingSource" AS "source", "ratingUrl" AS "url" FROM "ProductBlurb" WHERE "pinId" = ANY($1::integer[])`,
      [ids],
    );
    return new Map(
      rows.map((r) => [r.pinId, { blurb: r.blurb, rating: r.score != null && r.max != null && r.source ? { score: Number(r.score), max: Number(r.max), source: r.source, url: r.url } : null }]),
    );
  }

  // A product's line and rating, added or replaced. Only a pin the page
  // shelves may have one (the weekly job writes through this).
  static async saveBlurb(row: { pinId: number; blurb: string; sourceUrl?: string | null; rating?: { score: number; max: number; source: string; url?: string | null } | null }) {
    const blurb = row.blurb.trim();
    if (!blurb || blurb.length > 400) throw new Error('A blurb is 1 to 400 characters');
    const r = row.rating ?? null;
    if (r && !(r.max > 0 && r.score >= 0 && r.score <= r.max && r.source.trim())) throw new Error('A rating needs a score from 0 to its maximum, and its source');
    await db.query(
      `INSERT INTO "ProductBlurb" ("pinId", "blurb", "sourceUrl", "ratingScore", "ratingMax", "ratingSource", "ratingUrl") VALUES ($1, $2, $3, $4, $5, $6, $7)
       ON CONFLICT ("pinId") DO UPDATE SET "blurb" = $2, "sourceUrl" = $3, "ratingScore" = $4, "ratingMax" = $5, "ratingSource" = $6, "ratingUrl" = $7, "updatedAt" = now()`,
      [row.pinId, blurb, row.sourceUrl ?? null, r?.score ?? null, r?.max ?? null, r?.source.trim() ?? null, r?.url ?? null],
    );
  }

  // The products the page shelves that need a look: no line yet (new to the
  // page) or a line older than staleDays.
  static async needingReview(shelves: string[], perShelf: number, staleDays: number, minConfidence: number | null) {
    const out: { shelf: string; pinId: number; productName: string; title: string; description: string | null; company: string | null; blurb: string | null; blurbDays: number | null; rating: string | null }[] = [];
    for (const shelf of shelves) {
      const ids = await Products.shelfIds(shelf, perShelf, minConfidence);
      if (!ids.length) continue;
      const rows = await db.query<{ id: number; productName: string; title: string; description: string | null; company: string | null; blurb: string | null; days: number | null; rating: string | null }>(
        `SELECT "p"."id", "p"."productName", "p"."title", "p"."description", "c"."name"::text AS "company", "b"."blurb",
                extract(day FROM now() - "b"."updatedAt")::int AS "days",
                CASE WHEN "b"."ratingScore" IS NULL THEN NULL ELSE "b"."ratingScore" || '/' || "b"."ratingMax" || ' ' || "b"."ratingSource" END AS "rating"
         FROM "Pin" AS "p" LEFT JOIN "Company" AS "c" ON "c"."id" = "p"."companyId" LEFT JOIN "ProductBlurb" AS "b" ON "b"."pinId" = "p"."id"
         WHERE "p"."id" = ANY($1::integer[]) AND ("b"."pinId" IS NULL OR "b"."updatedAt" < now() - make_interval(days => $2::integer))`,
        [ids, staleDays],
      );
      out.push(...rows.map((r) => ({ shelf, pinId: r.id, productName: r.productName, title: r.title, description: r.description, company: r.company, blurb: r.blurb, blurbDays: r.days, rating: r.rating })));
    }
    return out;
  }
}
