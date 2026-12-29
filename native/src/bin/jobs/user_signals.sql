SELECT "s"."pinId", "s"."kind", "s"."at", "p"."title",
         ARRAY(SELECT "cat"."name"::text FROM "PinTag" AS "cat" WHERE "cat"."pinId" = "p"."id" AND "cat"."kind" = 'category' ORDER BY "cat"."id") AS "categories",
         "c"."name"::text AS "company"
       FROM (
         SELECT "pinId", 'open' AS "kind", "day"::timestamp AT TIME ZONE 'UTC' AS "at" FROM "PinView" WHERE "viewer" = $2
         UNION ALL
         SELECT "pinId", 'watch', COALESCE("utcUpdatedDateTime", "utcCreatedDateTime") FROM "Favorite" WHERE "userId" = $1 AND "utcDeletedDateTime" IS NULL
         UNION ALL
         SELECT "pinId", 'like', COALESCE("utcUpdatedDateTime", "utcCreatedDateTime") FROM "Like" WHERE "userId" = $1 AND "like" AND "utcDeletedDateTime" IS NULL
         UNION ALL
         SELECT "pinId", 'comment', "utcCreatedDateTime" FROM "Comment" WHERE "userId" = $1 AND "utcDeletedDateTime" IS NULL
       ) AS "s"
         JOIN "Pin" AS "p" ON "p"."id" = "s"."pinId" AND "p"."utcDeletedDateTime" IS NULL
         LEFT JOIN "Company" AS "c" ON "c"."id" = "p"."companyId" ORDER BY s.at DESC,s."pinId" DESC,s.kind
