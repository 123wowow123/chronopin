WITH "hits" AS (
        SELECT DISTINCT "tg"."name", "tg"."kind", "Pin"."id" AS "pinId"
        FROM "Pin"
          INNER JOIN "PinTagView" AS "tg" ON "tg"."pinId" = "Pin"."id" AND "tg"."kind" <> 'reserved' AND "tg"."name" NOT IN ('Predicted'::citext, 'New'::citext, 'Updated'::citext, 'Proposed'::citext, 'In Progress'::citext, 'Completed'::citext, 'Withdrawn'::citext, 'Rumor'::citext, 'Seasonal'::citext)
        WHERE "Pin"."utcDeletedDateTime" IS NULL AND ($4::integer[] IS NULL OR "Pin"."id"=ANY($4))
          AND ($1::timestamptz IS NULL OR ("Pin"."utcCreatedDateTime" >= $1 OR EXISTS (SELECT 1 FROM "PinUpdate" AS "pu" WHERE "pu"."pinId" = "Pin"."id" AND "pu"."utcCreatedDateTime" >= $1)))
          AND ($2::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "Pin"."id"), $2) >= $2 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "Pin"."id" AND ("pt"."name" = 'Predicted'::citext OR ("Pin"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))))
      ),
      "counts" AS (
        SELECT "name", min("name"::text) AS "spelling", min("kind") AS "kind", COUNT(DISTINCT "pinId")::integer AS "count"
        FROM "hits"
        GROUP BY "name"
        ORDER BY (min("kind") = 'category') DESC, 4 DESC, 2
        LIMIT $3
      ),
      "homes" AS (
        SELECT "h"."name", "c"."name"::text AS "category",
          row_number() OVER (PARTITION BY "h"."name" ORDER BY COUNT(*) DESC, min("c"."name"::text)) AS "rank"
        FROM "hits" AS "h"
          INNER JOIN "counts" ON "counts"."name" = "h"."name" AND "counts"."kind" <> 'category'
          INNER JOIN "PinTag" AS "c" ON "c"."pinId" = "h"."pinId" AND "c"."kind" = 'category'
        GROUP BY "h"."name", "c"."name"
      )
      SELECT "counts"."spelling" AS "name", "counts"."kind", "counts"."count", "homes"."category"
      FROM "counts"
        LEFT JOIN "homes" ON "homes"."name" = "counts"."name" AND "homes"."rank" = 1
      ORDER BY "counts"."count" DESC, "counts"."spelling"
