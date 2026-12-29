WITH due AS (
 SELECT f."userId",p."userId" AS actor,p.id,p."utcStartDateTime" AS start,
 CASE WHEN p."utcStartDateTime"<=now() THEN 'start' ELSE 'soon' END AS kind
 FROM "Favorite" f
 JOIN "Pin" p ON p.id=f."pinId" AND NOT p."allDay" AND p."utcDeletedDateTime" IS NULL
 JOIN "User" u ON u.id=f."userId" AND u."utcDeletedDateTime" IS NULL
 WHERE f."utcDeletedDateTime" IS NULL
 AND ((p."utcStartDateTime" > now()-interval '10 minutes' AND p."utcStartDateTime"<=now())
 OR (u."remindBeforeStart" AND p."utcStartDateTime">now()+interval '5 minutes' AND p."utcStartDateTime"<=now()+interval '15 minutes'))
 AND NOT EXISTS (SELECT FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN ((u.id,p."userId"),(p."userId",u.id)))
 AND NOT EXISTS (SELECT FROM "CompanyBlock" c WHERE c."userId"=u.id AND c."companyId"=p."companyId")
), written AS (
 INSERT INTO "Notification" ("userId","actorId",type,"pinId","pinStart")
 SELECT "userId",actor,kind,id,start FROM due
 ON CONFLICT ("userId","pinId",type,"pinStart") WHERE type IN ('start','soon') DO NOTHING
 RETURNING "userId",type,"pinId","pinStart"
)
SELECT w."userId",u."localePreference",w.type,w."pinId",p.title,
 round(extract(epoch FROM w."pinStart"-now())/60)::int
FROM written w JOIN "User" u ON u.id=w."userId" JOIN "Pin" p ON p.id=w."pinId"
