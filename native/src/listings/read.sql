SELECT jsonb_build_object(
 'id',l.id,'pinId',l."pinId",'title',l.title,'kind',l.kind,'status',l.status,'price',l.price,'currency',l.currency,
 'description',l.description,'details',l.details,'photos',l.photos,'video',l.video,
 'utcCreatedDateTime',to_char(l."utcCreatedDateTime",'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
 'utcUpdatedDateTime',to_char(l."utcUpdatedDateTime",'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
 'location',CASE WHEN l."locationLatitude" IS NOT NULL AND l."locationLongitude" IS NOT NULL THEN
 jsonb_build_object('latitude',l."locationLatitude",'longitude',l."locationLongitude",'name',l."locationName") END,
 'seller',jsonb_build_object('id',u.id,'userName',u."userName",'pictureUrl',u."pictureUrl"),
 'sellerRating',(SELECT jsonb_build_object('average',round(avg(stars),1),'count',count(*)) FROM "ListingRating" WHERE role='seller' AND "rateeId"=u.id))
 || CASE WHEN $1::integer IS NOT NULL THEN jsonb_build_object('asked',EXISTS(
 SELECT FROM "Message" m JOIN "ConversationMember" cm ON cm."conversationId"=m."conversationId"
 WHERE m."listingId"=l.id AND cm."userId"=$1)) ELSE '{}'::jsonb END
 || CASE WHEN $2::text='mine' THEN jsonb_build_object('pinTitle',(SELECT title FROM "Pin" WHERE id=l."pinId"),
 'chats',(SELECT count(DISTINCT "conversationId") FROM "Message" WHERE "listingId"=l.id)) ELSE '{}'::jsonb END
 FROM "Listing" l JOIN "User" u ON u.id=l."userId"
 WHERE l."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL
 AND CASE $2
 WHEN 'mine' THEN u.id=$3::int
 WHEN 'one' THEN l.id=$3
 ELSE l.status<>'sold' AND ($1 IS NULL OR NOT EXISTS(
   SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,u.id),(u.id,$1))))
 AND CASE WHEN $2='pin' THEN l."pinId"=$3 ELSE
   l."locationLatitude" IS NOT NULL AND l."locationLongitude" IS NOT NULL
   AND (cardinality($4::int[])=0 OR l."pinId"=ANY($4))
   AND ($5::timestamptz IS NULL OR l."utcCreatedDateTime">=$5)
   AND (cardinality($6::text[])=0 OR EXISTS(SELECT FROM "PinTagView" t WHERE t."pinId"=l."pinId" AND t.name=ANY($6::text[]::citext[])))
   AND NOT EXISTS(SELECT FROM "PinTagView" t WHERE t."pinId"=l."pinId" AND t.name=ANY($7::text[]::citext[]))
 END END
 ORDER BY CASE WHEN $2='mine' THEN l."utcUpdatedDateTime" END DESC,l.id DESC LIMIT CASE WHEN $2='map' THEN 2000 END
