WITH region AS MATERIALIZED (
 SELECT "sourceKey",profile FROM "RestaurantContent" WHERE enabled AND profile->'tile'->>'regionSlug'=$1
), venues AS MATERIALIZED (
 SELECT "sourceKey",profile FROM "RestaurantSpecialVenue" WHERE enabled AND "regionSlug"=$1
), urls AS (
 SELECT DISTINCT regexp_replace(btrim(profile->>'pinSourceUrl'),'^https?://','','i') AS src,"sourceKey" FROM region
 UNION SELECT regexp_replace(btrim(profile->>'pinSourceUrl'),'^https?://','','i'),"sourceKey" FROM venues
), matched AS (
 SELECT DISTINCT ON (u."sourceKey") p.id,u."sourceKey" FROM urls u JOIN "Pin" p
 ON regexp_replace(btrim(p."sourceUrl"),'^https?://','','i')=u.src
 WHERE p."utcDeletedDateTime" IS NULL ORDER BY u."sourceKey",p.id
), entries AS (
 SELECT * FROM matched
 UNION ALL
 SELECT p.id,NULL FROM "Pin" p JOIN "PinTag" t ON t."pinId"=p.id AND t.name=$2::text::citext
 WHERE $3::boolean AND p."utcDeletedDateTime" IS NULL
 AND EXISTS (SELECT 1 FROM "PinTag" a WHERE a."pinId"=p.id AND a.name='Restaurant Opening')
 AND EXISTS (SELECT 1 FROM "PinTag" a WHERE a."pinId"=p.id AND a.name='Food' AND a.kind='category')
 AND NOT EXISTS(SELECT 1 FROM matched m WHERE m.id=p.id)
 AND NOT EXISTS(SELECT 1 FROM "RestaurantContent" c WHERE regexp_replace(btrim(c.profile->>'pinSourceUrl'),'^https?://','','i')=regexp_replace(btrim(p."sourceUrl"),'^https?://','','i') AND (NOT c.enabled OR c.profile?'tile'))
)
SELECT p.id,p.title,p.address,p.description,p."sourceUrl",p."dateConfidence",p."dateConfidenceReasoning",co.name AS company,
 to_char(p."utcStartDateTime" AT TIME ZONE 'UTC','YYYY-MM-DD') AS day,
 ST_Y(p.location::geometry) AS lat,ST_X(p.location::geometry) AS lon,r.profile->'tile' AS tile,
 r.profile->'details'->'kidsFriendly' AS kids,r.profile->'menu'->'menus' AS menus,
 v.profile AS venue,e."sourceKey",
 (SELECT jsonb_build_object('score',score,'scoreMax',"scoreMax",'source',source,'url',url) FROM "PinRating"
 WHERE "pinId"=p.id AND "scoreMax">0 AND score BETWEEN 0 AND "scoreMax" ORDER BY source LIMIT 1) AS rating,
 ARRAY(SELECT t.name::text FROM "PinTag" t WHERE t."pinId"=p.id ORDER BY t.id) AS tags,
 (SELECT jsonb_agg(jsonb_strip_nulls(jsonb_build_object('src',m."thumbName",'alt',p.title||' · restaurant photo','credit',coalesce(m."authorName",''),'sourceUrl',m."authorUrl",'originalUrl',m."originalUrl")) ORDER BY pm.weight DESC,m.id)
 FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId" WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL AND m.type='1' AND m."thumbName" IS NOT NULL) AS photos
FROM entries e JOIN "Pin" p ON p.id=e.id LEFT JOIN "Company" co ON co.id=p."companyId"
LEFT JOIN region r USING("sourceKey") LEFT JOIN venues v USING("sourceKey")
WHERE ($5::boolean OR CASE WHEN $4::boolean THEN v.profile IS NOT NULL WHEN $3 THEN (r.profile->'tile'->>'kind'='opening' OR e."sourceKey" IS NULL) ELSE r.profile->'tile'->>'kind'='top' END)
AND ($6::int=0 OR (
  NOT EXISTS (SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($6,p."userId"),(p."userId",$6)))
  AND NOT EXISTS (SELECT FROM "CompanyBlock" WHERE "userId"=$6 AND "companyId"=p."companyId")
))
ORDER BY p.id
