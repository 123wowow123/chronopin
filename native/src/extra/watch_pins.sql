WITH matched AS (
         SELECT DISTINCT ON (p."id")
           p."id", p."title", p."utcStartDateTime"::text AS "utcStartDateTime",
           p."utcCreatedDateTime"::text AS "utcCreatedDateTime",
           pe."id" AS "personId", pe."name" AS "personName", pe."slug" AS "personSlug", pe."photoUrl" AS "personPhotoUrl",
           (w."userId" IS NOT NULL) AS "watched"
         FROM "PinPerson" pp
         JOIN "Pin" p ON p."id" = pp."pinId" AND p."utcDeletedDateTime" IS NULL
         JOIN "Person" pe ON pe."id" = pp."personId"
         LEFT JOIN "PersonTradeWatch" w ON w."userId" = $1 AND w."personId" = pe."id" AND w."utcDeletedDateTime" IS NULL
         ORDER BY p."id", (w."userId" IS NOT NULL) DESC, pe."id"
       )
       SELECT * FROM matched
       ORDER BY "watched" DESC, "utcCreatedDateTime" DESC, "id" DESC
       LIMIT $2
