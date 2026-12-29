-- One statement adds all missing watches and records exactly one notice per viewer.
WITH RECURSIVE above AS (
 SELECT id,"parentId" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL
 UNION SELECT p.id,p."parentId" FROM above a JOIN "Pin" p ON p.id=a."parentId" WHERE p."utcDeletedDateTime" IS NULL
), tree AS (
 SELECT id FROM above UNION SELECT p.id FROM tree t JOIN "Pin" p ON p."parentId"=t.id WHERE p."utcDeletedDateTime" IS NULL
), eligible AS (
 SELECT DISTINCT u.id, p."userId" AS author, u."localePreference" AS locale
 FROM "ThreadWatch" w JOIN tree t ON t.id=w."pinId"
 JOIN "User" u ON u.id=w."userId" AND u."utcDeletedDateTime" IS NULL
 JOIN "Pin" p ON p.id=$1 AND p."userId"<>u.id
 WHERE w."pinId"<>$1 AND NOT EXISTS(
  SELECT FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN ((u.id,p."userId"),(p."userId",u.id))
 )
), watched AS (
 INSERT INTO "Favorite" ("userId","pinId","utcCreatedDateTime")
 SELECT id,$1,now() FROM eligible
 ON CONFLICT ("userId","pinId") DO UPDATE SET "utcUpdatedDateTime"=now(),"utcDeletedDateTime"=NULL
 WHERE "Favorite"."utcDeletedDateTime" IS NOT NULL
), notices AS (
 INSERT INTO "Notification" ("userId","actorId",type,"pinId")
 SELECT id,author,'thread',$1 FROM eligible
 ON CONFLICT ("userId","pinId") WHERE type='thread' DO NOTHING RETURNING "userId"
)
SELECT e.id,e.locale,p.title,
 (SELECT m."thumbName" FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
  WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL AND m."thumbName" IS NOT NULL
  ORDER BY pm.weight DESC,m.id LIMIT 1)
FROM notices n JOIN eligible e ON n."userId"=e.id JOIN "Pin" p ON p.id=$1
