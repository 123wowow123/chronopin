WITH written AS (
 INSERT INTO "Notification" ("userId","actorId",type,ticker)
 SELECT t."userId",t."userId",'ticker',$2::jsonb
 FROM "OwnTicker" t JOIN "User" u ON u.id=t."userId" AND u."utcDeletedDateTime" IS NULL
 WHERE t.symbol=$1 AND (t."utcCreatedDateTime" AT TIME ZONE 'America/New_York')::date<=($2::jsonb->>'day')::date
 ON CONFLICT DO NOTHING RETURNING "userId"
)
SELECT w."userId",u."localePreference" FROM written w JOIN "User" u ON u.id=w."userId"
