SELECT d.status,d.reason,d.score,d.verdict,d."verdictReasoning",
 jsonb_build_object('id',p.id,'title',p.title,'userId',p."userId",'allDay',p."allDay",
 'utcStartDateTime',p."utcStartDateTime",'utcCreatedDateTime',p."utcCreatedDateTime") ||
 CASE WHEN u."userName" IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('user',
 jsonb_strip_nulls(jsonb_build_object('id',u.id,'userName',u."userName",'pictureUrl',u."pictureUrl"))) END ||
 coalesce(to_jsonb(pic),'{}'::jsonb) AS pin
 FROM "PinDuplicate" d JOIN "Pin" a ON a.id=$1 AND a."utcDeletedDateTime" IS NULL
 JOIN "Pin" p ON p.id=CASE WHEN d."pinId"=$1 THEN d."otherPinId" ELSE d."pinId" END AND p."utcDeletedDateTime" IS NULL
 LEFT JOIN "User" u ON u.id=p."userId"
 LEFT JOIN LATERAL (SELECT m."thumbName",CASE WHEN m.type='1' THEN m."originalUrl" END AS "originalUrl"
 FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
 WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL
 ORDER BY pm.weight DESC,m.type='3' DESC,pm.id LIMIT 1) pic ON true
 WHERE $1 IN (d."pinId",d."otherPinId") AND ($2 IN (a."userId",p."userId")
 OR EXISTS(SELECT 1 FROM "User" WHERE id=$2 AND role='admin' AND "utcDeletedDateTime" IS NULL))
 ORDER BY d.status='suggested' DESC,CASE d.verdict WHEN 'same' THEN 0 WHEN 'unsure' THEN 1 WHEN 'different' THEN 3 ELSE 2 END,d.score DESC NULLS LAST,p.id
