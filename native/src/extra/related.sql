WITH "me" AS (
        SELECT "companyId", "utcStartDateTime" FROM "Pin" WHERE "id" = $1
      ),
      "shared" AS (
        SELECT "t"."name", count(*) AS "n"
        FROM "PinTagCache" AS "t"
        WHERE "t"."name" IN (SELECT "name" FROM "PinTagCache" WHERE "pinId" = $1)
        GROUP BY "t"."name"
        HAVING count(*) <= $3
      ),
      "scored" AS (
        SELECT "t"."pinId" AS "id", sum(1.0 / ln(1 + "s"."n")) AS "score"
        FROM "PinTagCache" AS "t" JOIN "shared" AS "s" ON "s"."name" = "t"."name"
        WHERE "t"."pinId" <> $1
        GROUP BY "t"."pinId"
        UNION ALL
        SELECT "p"."id", 2.0 FROM "Pin" AS "p", "me"
        WHERE "me"."companyId" IS NOT NULL AND "p"."companyId" = "me"."companyId" AND "p"."id" <> $1
      )
      SELECT "p"."id"
      FROM (SELECT "id", sum("score") AS "score" FROM "scored" GROUP BY "id") AS "r"
        JOIN "Pin" AS "p" ON "p"."id" = "r"."id", "me"
      WHERE "p"."utcDeletedDateTime" IS NULL
      ORDER BY "r"."score" DESC, abs(extract(epoch FROM "p"."utcStartDateTime" - "me"."utcStartDateTime")), "p"."id"
      LIMIT $2
