json_build_object('id',m.id,'conversationId',m."conversationId",'senderId',m."senderId",
 'body',m.body,'images',coalesce(m.images,'{}'),'listingId',m."listingId",
 'utcCreatedDateTime',to_char(m."utcCreatedDateTime",'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
 'unsent',m."utcUnsentDateTime" IS NOT NULL,
 'replyTo',(SELECT json_build_object('id',r.id,'senderId',r."senderId",'body',r.body,
 'images',cardinality(r.images),'unsent',r."utcUnsentDateTime" IS NOT NULL)
 FROM "Message" r WHERE r.id=m."replyToId" AND r."conversationId"=m."conversationId"))
