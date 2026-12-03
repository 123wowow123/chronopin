import type { AssetClass } from '@/lib/stocks';
import * as db from '../db';
import type { Row } from '../db';

export type CompanyRelationRow = {
  id: number;
  companyId: number;
  symbol: string;
  name: string | null;
  assetClass: AssetClass;
  relation: 'related' | 'supplier' | 'competitor';
  note: string | null;
  origin: 'claude' | 'manual';
};

export type CompetitorTicker = { symbol: string; name: string | null; note: string | null };

export type PinRelationRow = CompanyRelationRow & { relation: 'related' | 'supplier' };

// A company's related and supplier companies' tickers (0030), and its
// competitors' (0277).
export default class CompanyRelation {
  // The ones its pins carry: competitors stay on the company page.
  static forCompany(companyId: number): Promise<PinRelationRow[]> {
    return db.query(
      `SELECT "id", "companyId", "symbol", "name", "assetClass", "relation", "note", "origin" FROM "CompanyRelation" WHERE "companyId" = $1 AND "relation" <> 'competitor' ORDER BY "relation", "id"`,
      [companyId],
    );
  }

  // The competitors set on the company, then the listed makers of the products
  // its pins name as rivals (PinCompetitor), most often named first.
  static competitorsOf(companyId: number, limit = 6): Promise<CompetitorTicker[]> {
    return db.query(
      `WITH "found" AS (
         SELECT upper("symbol") AS "symbol", "name", "note", 0 AS "source", "id" AS "rank"
         FROM "CompanyRelation" WHERE "companyId" = $1 AND "relation" = 'competitor'
         UNION ALL
         SELECT upper("m"."tickerSymbol"), "m"."name"::text, NULL, 1, -COUNT(*)::integer
         FROM "Pin" AS "p"
         JOIN "PinCompetitor" AS "pc" ON "pc"."pinId" = "p"."id"
         JOIN "Company" AS "m" ON "m"."name" = "pc"."maker" AND "m"."id" <> $1
         WHERE "p"."companyId" = $1 AND "p"."utcDeletedDateTime" IS NULL AND "m"."tickerSymbol" IS NOT NULL
         GROUP BY "m"."id"
       ), "once" AS (
         SELECT DISTINCT ON ("symbol") * FROM "found" ORDER BY "symbol", "source", "rank"
       )
       SELECT "symbol", "name", "note" FROM "once"
       WHERE "symbol" IS DISTINCT FROM (SELECT upper("tickerSymbol") FROM "Company" WHERE "id" = $1)
       ORDER BY "source", "rank", "symbol" LIMIT $2`,
      [companyId, limit],
    );
  }

  // Adds or replaces one; a hand-set relation is not overwritten by Claude's.
  static async set(companyId: number, r: Omit<CompanyRelationRow, 'id' | 'companyId'>): Promise<void> {
    await db.query(
      `INSERT INTO "CompanyRelation" ("companyId", "symbol", "name", "assetClass", "relation", "note", "origin") VALUES ($1, $2, $3, $4, $5, $6, $7)
       ON CONFLICT ("companyId", "symbol") DO UPDATE SET "name" = EXCLUDED."name", "assetClass" = EXCLUDED."assetClass",
         "relation" = EXCLUDED."relation", "note" = EXCLUDED."note", "origin" = EXCLUDED."origin"
       WHERE "CompanyRelation"."origin" = 'claude' OR EXCLUDED."origin" = 'manual'`,
      [companyId, r.symbol, r.name, r.assetClass, r.relation, r.note, r.origin],
    );
  }

  static async markChecked(companyId: number): Promise<void> {
    await db.query(`UPDATE "Company" SET "utcRelationsCheckedDateTime" = now() WHERE "id" = $1`, [companyId]);
  }

  static getAll(): Promise<Row[]> {
    return db.query(`SELECT * FROM "CompanyRelation" ORDER BY "id"`);
  }

  static async restore(rows: Row[] = []): Promise<void> {
    for (const r of rows) {
      await db.query(
        `INSERT INTO "CompanyRelation" ("id", "companyId", "symbol", "name", "assetClass", "relation", "note", "origin", "utcCreatedDateTime")
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT DO NOTHING`,
        [r.id, r.companyId, r.symbol, r.name, r.assetClass, r.relation, r.note, r.origin, r.utcCreatedDateTime],
      );
    }
    await db.query(`SELECT setval(pg_get_serial_sequence('"CompanyRelation"', 'id'), GREATEST((SELECT MAX("id") FROM "CompanyRelation"), 1))`);
  }
}
