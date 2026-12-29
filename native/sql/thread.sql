WITH RECURSIVE "thread" ("seed", "id", "parentId") AS (
        SELECT "id", "id", "parentId"
        FROM "Pin"
        WHERE "id" = ANY($1::integer[]) AND "utcDeletedDateTime" IS NULL
      UNION
        SELECT "t"."seed", "p"."id", "p"."parentId"
        FROM "thread" AS "t"
          JOIN "Pin" AS "p" ON ("p"."id" = "t"."parentId" OR "p"."parentId" = "t"."id")
        WHERE "p"."utcDeletedDateTime" IS NULL
    )
    SELECT "t"."seed" AS "id", round(avg((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "p"."id")))::integer AS "threadConfidence"
    FROM "thread" AS "t"
      JOIN "Pin" AS "p" ON "p"."id" = "t"."id"
    WHERE "t"."id" <> "t"."seed"
    GROUP BY "t"."seed"
