SELECT
         (SELECT COUNT(*)::int FROM "PersonTradeWatchAll" w JOIN "User" u ON u."id" = w."userId"
           WHERE w."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL) AS "watcherCount",
         EXISTS (SELECT 1 FROM "PersonTradeWatchAll" WHERE "userId" = $1 AND "utcDeletedDateTime" IS NULL) AS "watching"
