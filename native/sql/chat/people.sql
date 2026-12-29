SELECT row_to_json(r) FROM (SELECT "u"."id", "u"."userName", "u"."pictureUrl"
       FROM "User" AS "u"
       WHERE "u"."utcDeletedDateTime" IS NULL AND "u"."id" <> $1 AND "u"."userName" ~* $2
         AND NOT EXISTS(SELECT 1 FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,u.id),(u.id,$1)))
         AND (EXISTS (SELECT 1 FROM "Pin" WHERE "Pin"."userId" = "u"."id" AND "Pin"."utcDeletedDateTime" IS NULL)
           OR EXISTS (SELECT 1 FROM "Follow" AS "f" WHERE "f"."utcDeletedDateTime" IS NULL
                        AND (("f"."followerId" = $1 AND "f"."followeeId" = "u"."id") OR ("f"."followerId" = "u"."id" AND "f"."followeeId" = $1)))
           OR EXISTS (SELECT 1 FROM "ConversationMember" AS "a" JOIN "ConversationMember" AS "b" ON "b"."conversationId" = "a"."conversationId"
                        WHERE "a"."userId" = $1 AND "b"."userId" = "u"."id"))
       ORDER BY "u"."userName"
       LIMIT 8) r
