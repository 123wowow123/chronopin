SELECT json_build_object('id',c.id,'other',json_build_object('id',o.id,'userName',o."userName",'pictureUrl',o."pictureUrl"),
 'lastMessage',{message},'online',false,
 'unread',m."senderId"<>$1 AND m.id>coalesce(me."lastReadMessageId",0),
 'otherLastReadMessageId',them."lastReadMessageId",
 'marketplace',EXISTS(SELECT FROM "Message" l WHERE l."conversationId"=c.id AND l."listingId" IS NOT NULL)),
 count(*) FILTER (WHERE m."senderId"<>$1 AND m.id>coalesce(me."lastReadMessageId",0)) OVER ()
FROM "ConversationMember" me
JOIN "Conversation" c ON c.id=me."conversationId"
JOIN "User" o ON o.id=CASE WHEN c."userLowId"=$1 THEN c."userHighId" ELSE c."userLowId" END AND o."utcDeletedDateTime" IS NULL
JOIN "Message" m ON m.id=c."lastMessageId"
LEFT JOIN "ConversationMember" them ON them."conversationId"=c.id AND them."userId"=o.id
WHERE me."userId"=$1 AND $1 IN (c."userLowId",c."userHighId")
 AND NOT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,o.id),(o.id,$1)))
ORDER BY c."utcLastMessageDateTime" DESC LIMIT $2
