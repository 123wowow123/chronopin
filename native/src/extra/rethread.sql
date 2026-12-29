-- Rank the confirmed group, retain its best external parent, and move
-- responses unless that would make the chosen canonical pin its own ancestor.
WITH RECURSIVE g AS (SELECT "pinDuplicateGroup"($1) ids),
winner AS (
 SELECT p.id,p."parentId" FROM "Pin" p,g
 WHERE p.id=ANY(g.ids) AND p."utcDeletedDateTime" IS NULL
 ORDER BY (p."parentId" IS NOT NULL AND NOT p."parentId"=ANY(g.ids)) DESC,
 (SELECT count(*) FROM "Pin" c WHERE c."parentId"=p.id AND c."utcDeletedDateTime" IS NULL AND NOT c.id=ANY(g.ids)) DESC,
 (SELECT count(*) FROM "Favorite" f WHERE f."pinId"=p.id) DESC,
 (SELECT count(*) FROM "PinView" v WHERE v."pinId"=p.id) DESC,
 (SELECT count(*) FROM "Like" l WHERE l."pinId"=p.id) DESC,
 p."utcCreatedDateTime",p.id LIMIT 1
), ancestors AS (
 SELECT * FROM winner UNION SELECT p.id,p."parentId" FROM ancestors a JOIN "Pin" p ON p.id=a."parentId"
)
UPDATE "Pin" p SET "parentId"=CASE WHEN p.id=ANY(g.ids) OR p.id IN(SELECT id FROM ancestors) THEN NULL ELSE w.id END
FROM g,winner w WHERE p."utcDeletedDateTime" IS NULL AND p."parentId" IS NOT NULL
AND ((p.id=ANY(g.ids) AND p.id<>w.id) OR (p."parentId"=ANY(g.ids) AND (p.id=ANY(g.ids) OR p."parentId"<>w.id)))
