SELECT
         (SELECT COUNT(*)::int FROM "PersonTradeWatch" w JOIN "User" u ON u."id" = w."userId"
           WHERE w."personId" = $1 AND w."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL) AS "watcherCount",
         EXISTS (SELECT 1 FROM "PersonTradeWatch" WHERE "personId" = $1 AND "userId" = $2 AND "utcDeletedDateTime" IS NULL) AS "watching"
