SELECT DISTINCT i FROM "Message" m
JOIN "ConversationMember" me ON me."conversationId"=m."conversationId" AND me."userId"=$1,
unnest(m.images) i WHERE m.images && $2::text[]
