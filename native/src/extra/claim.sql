), claimed AS (
 UPDATE "MoveAlert" a SET baseline=$4::jsonb,
 "utcLastAlertDateTime"=CASE WHEN $5::jsonb IS NULL THEN a."utcLastAlertDateTime" ELSE now() END
 FROM eligible e
 WHERE a.id=$1 AND e.id=a.id AND a.xmin::text=$2
 AND a."utcDeletedDateTime" IS NULL AND a.baseline IS NOT DISTINCT FROM $3::jsonb
 RETURNING a."userId",a."pinId"
)
INSERT INTO "Notification" ("userId","actorId",type,"pinId",move)
SELECT "userId","userId",'move',"pinId",$5::jsonb FROM claimed WHERE $5::jsonb IS NOT NULL
RETURNING "userId"
