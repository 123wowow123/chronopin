UPDATE "ConversationMember" AS "me" SET "lastReadMessageId" = "c"."lastMessageId"
       FROM "Conversation" AS "c"
       WHERE "c"."id" = "me"."conversationId" AND "me"."userId" = $1 AND "c"."userLowId" = $2 AND "c"."userHighId" = $3
         AND "me"."lastReadMessageId" IS DISTINCT FROM "c"."lastMessageId"
       RETURNING "c"."id" AS "conversationId", "c"."lastMessageId" AS "messageId"
