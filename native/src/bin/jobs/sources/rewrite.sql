-- The caller holds the pin's row lock and has verified the input wiki versions.
-- Include a rewrite under the latest change for up to three days, once only.
WITH RECURSIVE previous AS MATERIALIZED (
 SELECT id,"userId","longFormSummary" AS summary,"utcCreatedDateTime" AS posted
 FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL
), saved AS (
 UPDATE "Pin" p SET "longFormSummary"=$2,"utcUpdatedDateTime"=now()
 FROM previous b WHERE p.id=b.id AND nullif(btrim(b.summary),'') IS DISTINCT FROM btrim($2)
 RETURNING p.id,b."userId",b.posted,
 jsonb_build_array(jsonb_build_object('field','longFormSummary','before',nullif(btrim(b.summary),''),'after',btrim($2))) AS changes
), recent AS (
 SELECT id,kind,changes FROM "PinUpdate" WHERE "pinId"=$1 AND "utcCreatedDateTime">=now()-interval '72 hours'
 ORDER BY "utcCreatedDateTime" DESC,id DESC LIMIT 1 FOR UPDATE
), folded AS (
 UPDATE "PinUpdate" e SET changes=e.changes||s.changes,note=coalesce($3,e.note)
 FROM recent r,saved s WHERE e.id=r.id AND r.kind<>'summary' AND s.posted<now()-interval '1 hour'
 AND NOT r.changes @> '[{"field":"longFormSummary"}]'::jsonb
 RETURNING e."userId"
), recorded AS (
 INSERT INTO "PinUpdate"("pinId",kind,changes,note)
 SELECT id,'summary',changes,$3 FROM saved WHERE posted<now()-interval '1 hour' AND NOT EXISTS(SELECT FROM folded)
), actor AS (
 SELECT coalesce((SELECT "userId" FROM folded),s."userId") AS id FROM saved s WHERE s.posted<now()-interval '1 hour'
), above AS (
 SELECT id,"parentId" FROM "Pin" WHERE id=$1 AND EXISTS(SELECT FROM actor)
 UNION SELECT p.id,p."parentId" FROM above a JOIN "Pin" p ON p.id=a."parentId" WHERE p."utcDeletedDateTime" IS NULL
), tree AS (
 SELECT id FROM above UNION SELECT p.id FROM tree t JOIN "Pin" p ON p."parentId"=t.id WHERE p."utcDeletedDateTime" IS NULL
), watchers AS (
 SELECT "userId" FROM "Favorite" WHERE "pinId"=$1 AND "utcDeletedDateTime" IS NULL
 UNION SELECT w."userId" FROM "ThreadWatch" w JOIN tree t ON t.id=w."pinId"
), notices AS (
 INSERT INTO "Notification"("userId","actorId",type,"pinId")
 SELECT u.id,a.id,'update',$1 FROM watchers w JOIN "User" u ON u.id=w."userId" AND u."utcDeletedDateTime" IS NULL
 JOIN actor a ON a.id<>u.id WHERE NOT EXISTS(SELECT FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN ((u.id,a.id),(a.id,u.id)))
 ON CONFLICT ("userId","pinId") WHERE type='update' AND "utcReadDateTime" IS NULL AND "utcDeletedDateTime" IS NULL
 DO UPDATE SET "actorId"=excluded."actorId","utcCreatedDateTime"=now()
 RETURNING "userId",(xmax=0) AS inserted
)
SELECT u.id,u."localePreference",p.title,
 (SELECT m."thumbName" FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
  WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL AND m."thumbName" IS NOT NULL
  ORDER BY pm.weight DESC,m.id LIMIT 1)
FROM notices n JOIN "User" u ON n."userId"=u.id JOIN "Pin" p ON p.id=$1
WHERE n.inserted
