SELECT pe."id", pe."name", pe."slug", pe."photoUrl", pe."role", pe."office", pe."party", pe."jurisdiction",
              (SELECT COUNT(*)::int FROM "PersonTrade" t WHERE t."personId" = pe."id") AS "tradeCount",
              (SELECT MAX(t."filedDate")::text FROM "PersonTrade" t WHERE t."personId" = pe."id") AS "lastFiledDate",
              (SELECT COUNT(*)::int FROM "PinPerson" pp JOIN "Pin" p ON p."id" = pp."pinId" AND p."utcDeletedDateTime" IS NULL WHERE pp."personId" = pe."id") AS "pinCount"
       FROM "PersonTradeWatch" w
       JOIN "Person" pe ON pe."id" = w."personId"
       WHERE w."userId" = $1 AND w."utcDeletedDateTime" IS NULL
       ORDER BY w."utcCreatedDateTime" DESC
