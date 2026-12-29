INSERT INTO "Notification" ("userId", "actorId", "type", "personId", "tradeFiling")
      SELECT w."userId", w."userId", 'trade', $1, $2
      FROM (
        SELECT "userId" FROM "PersonTradeWatch" WHERE "personId" = $1 AND "utcDeletedDateTime" IS NULL
        UNION
        SELECT "userId" FROM "PersonTradeWatchAll" WHERE "utcDeletedDateTime" IS NULL
      ) w
      JOIN "User" u ON u."id" = w."userId" AND u."utcDeletedDateTime" IS NULL
      ON CONFLICT ("userId", "personId", "tradeFiling") WHERE "type" = 'trade'
      DO NOTHING
      RETURNING "userId"
