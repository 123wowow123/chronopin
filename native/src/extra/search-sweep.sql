WITH claimed AS (
 UPDATE "SearchAlert" s SET "utcLastCheckedDateTime"=$3
 FROM "User" u WHERE s.id=$1 AND s."utcLastCheckedDateTime"=$2 AND s.xmin::text=$4
 AND s."utcDeletedDateTime" IS NULL AND (s."notifyBell" OR s."notifyDigest")
 AND u.id=s."userId" AND u."utcDeletedDateTime" IS NULL
 RETURNING s.id,s."userId",s."notifyBell"
), fresh AS (
 INSERT INTO "SearchAlertMatch" ("searchAlertId","pinId")
 SELECT c.id,p.id FROM claimed c CROSS JOIN "Pin" p
 WHERE p.id=ANY($5::int[]) AND p."utcDeletedDateTime" IS NULL
 AND p."utcCreatedDateTime">$2 AND p."utcCreatedDateTime"<=$3
 AND NOT EXISTS (SELECT FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN ((c."userId",p."userId"),(p."userId",c."userId")))
 AND NOT EXISTS (SELECT FROM "CompanyBlock" x WHERE x."userId"=c."userId" AND x."companyId"=p."companyId")
 ON CONFLICT DO NOTHING RETURNING "searchAlertId","pinId"
)
INSERT INTO "Notification" ("userId","actorId",type,"pinId","searchAlertId")
SELECT c."userId",p."userId",'search',p.id,c.id
FROM fresh f JOIN claimed c ON f."searchAlertId"=c.id JOIN "Pin" p ON p.id=f."pinId"
WHERE c."notifyBell" AND c."userId"<>p."userId"
ON CONFLICT DO NOTHING
