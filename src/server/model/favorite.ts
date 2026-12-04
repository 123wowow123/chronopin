import * as db from '../db';
import type { Row } from '../db';
import PinUserLink from './pinUserLink';

const prop = ['id', 'utcCreatedDateTime', 'utcUpdatedDateTime'];

// A user watching a pin.
export default class Favorite extends PinUserLink {
  protected get props() {
    return prop;
  }

  async save() {
    try {
      return await upsert(this);
    } catch (err) {
      console.log(`Favorite '${this.id}' save err:`, err);
      throw err;
    }
  }

  update() {
    return this.save();
  }

  // Soft deletes.
  async delete() {
    const rows = await db.query(
      `UPDATE "Favorite" SET "utcDeletedDateTime" = now() WHERE "id" = $1 RETURNING "utcDeletedDateTime"`,
      [this.id],
    );
    return deleted(this, rows);
  }

  async deleteByPinId() {
    const rows = await db.query(
      `UPDATE "Favorite" SET "utcDeletedDateTime" = now() WHERE "pinId" = $1 AND "userId" = $2 RETURNING "utcDeletedDateTime"`,
      [this.pinId, this.userId],
    );
    return deleted(this, rows);
  }

  static async queryById(id: number) {
    const rows = await db.query(`SELECT "id", "userId", "pinId", "utcCreatedDateTime" FROM "Favorite" WHERE "id" = $1`, [id]);
    return { favorite: rows.length ? new Favorite(rows[0]) : undefined };
  }

  // Changes whenever this user watches or unwatches anything (or follows or
  // unfollows a company, whose predicted pins join the watch view): how many
  // rows are active, and when the latest change happened.
  static async listVersion(userId: number): Promise<string> {
    const rows = await db.query<{ count: number; changed: Date | null }>(
      `SELECT
         (SELECT count(*) FILTER (WHERE "utcDeletedDateTime" IS NULL)::integer FROM "Favorite" WHERE "userId" = $1)
           + (SELECT count(*) FILTER (WHERE "utcDeletedDateTime" IS NULL)::integer FROM "CompanyFollow" WHERE "userId" = $1) AS "count",
         GREATEST(
           (SELECT max(GREATEST("utcCreatedDateTime", "utcUpdatedDateTime", "utcDeletedDateTime")) FROM "Favorite" WHERE "userId" = $1),
           (SELECT max(GREATEST("utcCreatedDateTime", "utcUpdatedDateTime", "utcDeletedDateTime")) FROM "CompanyFollow" WHERE "userId" = $1)
         ) AS "changed"`,
      [userId],
    );
    return `${rows[0].count}:${rows[0].changed ? new Date(rows[0].changed).getTime() : 0}`;
  }

  // The pins this user watches, newest watch first, up to `limit`.
  static async listPinsFor(userId: number, limit = 100) {
    return db.query<{ id: number; title: string; thumb: string | null }>(
      `SELECT p."id", p."title", (SELECT CASE WHEN m."type" = 'video' THEN m."thumbName" ELSE COALESCE(m."originalUrl", m."thumbName") END
         FROM "PinMedium" pm JOIN "Medium" m ON m."id" = pm."mediumId"
         WHERE pm."pinId" = p."id" AND pm."utcDeletedDateTime" IS NULL
         ORDER BY pm."weight" DESC, m."id" LIMIT 1) AS "thumb" FROM "Favorite" f JOIN "Pin" p ON p."id" = f."pinId"
       WHERE f."userId" = $1 AND f."utcDeletedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL
       ORDER BY COALESCE(f."utcUpdatedDateTime", f."utcCreatedDateTime") DESC
       LIMIT $2`,
      [userId, limit],
    );
  }

  // How many pins this user watches that start in the next 7 days, and which
  // (the soonest first, up to 100). An all-day pin is a UTC day, counted from the viewer's today.
  static async weekAhead(userId: number, timeZone: string) {
    const rows = await db.query<{ id: number; utcStartDateTime: Date; allDay: boolean; watched: number }>(
      `SELECT p."id", p."utcStartDateTime", p."allDay", count(*) OVER ()::integer AS "watched"
       FROM "Favorite" f JOIN "Pin" p ON p."id" = f."pinId"
       WHERE f."userId" = $1 AND f."utcDeletedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL
         AND CASE WHEN p."allDay"
           THEN (p."utcStartDateTime" AT TIME ZONE 'UTC')::date - (now() AT TIME ZONE $2)::date BETWEEN 0 AND 6
           ELSE p."utcStartDateTime" >= now() AND p."utcStartDateTime" < now() + interval '7 days' END
       ORDER BY p."utcStartDateTime", p."id" LIMIT 100`,
      [userId, timeZone],
    );
    return { watched: rows[0]?.watched ?? 0, pins: rows.map(({ id, utcStartDateTime, allDay }) => ({ id, utcStartDateTime, allDay })) };
  }

  // Which of these pins this user watches. Answers the whole of a page at
  // once, so a page of cards can be cached with no viewer in it.
  static async watchedAmong(userId: number, pinIds: number[]): Promise<number[]> {
    if (!pinIds.length) {
      return [];
    }
    const rows = await db.query<{ pinId: number }>(
      `SELECT "pinId" FROM "Favorite"
       WHERE "userId" = $1 AND "pinId" = ANY($2::integer[]) AND "utcDeletedDateTime" IS NULL`,
      [userId, pinIds],
    );
    return rows.map((row) => row.pinId);
  }
}

// Saving the same user and pin again revives the existing row rather than
// adding a second one.
async function upsert(favorite: Favorite) {
  const values = [
    favorite.userId,
    favorite.pinId,
    favorite.utcCreatedDateTime || new Date(),
    favorite.utcUpdatedDateTime,
    favorite.utcDeletedDateTime,
  ].map((value) => (value === undefined ? null : value));
  const rows = await db.query(
    `
    INSERT INTO "Favorite" ("userId", "pinId", "utcCreatedDateTime", "utcUpdatedDateTime", "utcDeletedDateTime")
    VALUES ($1, $2, $3, $4, $5)
    ON CONFLICT ("userId", "pinId") DO UPDATE SET
        "utcUpdatedDateTime" = now(),
        "utcDeletedDateTime" = NULL
    RETURNING "id"`,
    values,
  );
  favorite.id = rows[0].id;
  return { favorite };
}

function deleted(favorite: Favorite, rows: Row[]) {
  const utcDeletedDateTime = rows.length ? rows[0].utcDeletedDateTime : undefined;
  favorite.utcDeletedDateTime = utcDeletedDateTime;
  return { utcDeletedDateTime, favorite };
}
