INSERT INTO "MessageReport" ("messageId", "userId", "reason", "body", "images")
       SELECT "m"."id", $4, $5, "m"."body", "m"."images"
       FROM "Message" AS "m" JOIN "Conversation" AS "c" ON "c"."id" = "m"."conversationId"
       WHERE "m"."id" = $1 AND "c"."userLowId" = $2 AND "c"."userHighId" = $3 AND "m"."senderId" <> $4 AND "m"."utcUnsentDateTime" IS NULL
       ON CONFLICT ("messageId", "userId") DO UPDATE
         SET "reason" = EXCLUDED."reason", "body" = EXCLUDED."body", "images" = EXCLUDED."images", "utcCreatedDateTime" = now(), "utcDismissedDateTime" = NULL, "dismissedByUserId" = NULL
       RETURNING "messageId"
