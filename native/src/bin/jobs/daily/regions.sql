SELECT "c"."name"::text AS "region", "p"."id", "p"."title",
         "p"."utcCreatedDateTime" AS "created", "p"."sourceUrl", "p"."dateConfidence",
         to_char("p"."utcStartDateTime", 'YYYY-MM-DD') AS "day",
         EXISTS (SELECT 1 FROM "PinTag" AS "o" WHERE "o"."pinId" = "p"."id" AND "o"."name" = 'Restaurant Opening') AS "opening"
       FROM "Pin" AS "p"
       LEFT JOIN "PinTag" AS "c" ON "c"."pinId" = "p"."id" AND "c"."name" = ANY($1::text[]::citext[])
       WHERE "p"."utcDeletedDateTime" IS NULL
         AND (("c"."name" IS NOT NULL
         AND EXISTS (SELECT 1 FROM "PinTag" AS "o" WHERE "o"."pinId" = "p"."id" AND "o"."name" = 'Restaurant Opening')
         AND EXISTS (SELECT 1 FROM "PinTag" AS "f" WHERE "f"."pinId" = "p"."id" AND "f"."name" = 'Food' AND "f"."kind" = 'category')) OR "p"."sourceUrl" = ANY($2::text[]))
       ORDER BY "p"."utcCreatedDateTime" DESC
