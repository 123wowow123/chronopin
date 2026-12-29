-- Re-read after delivery checks. A queued event never contains the message,
-- so unsending a message or blocking a participant takes effect immediately.
SELECT {message}, json_build_object('id',o.id,'userName',o."userName",'pictureUrl',o."pictureUrl")
FROM "Message" m JOIN "Conversation" c ON m."conversationId"=c.id
JOIN "User" o ON o.id=$3 AND o."utcDeletedDateTime" IS NULL
JOIN "ConversationMember" me ON me."conversationId"=c.id AND me."userId"=$2
WHERE m.id=$1 AND c."userLowId"=least($2,$3) AND c."userHighId"=greatest($2,$3)
AND NOT EXISTS(SELECT 1 FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($2,$3),($3,$2)))
