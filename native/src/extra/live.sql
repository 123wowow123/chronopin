WITH changes AS (
 SELECT id,CASE WHEN "utcDeletedDateTime" IS NOT NULL THEN 'remove'
  WHEN "utcCreatedDateTime">=$1 THEN 'save' ELSE 'update' END AS action,0 AS priority
 FROM "Pin" WHERE greatest("utcCreatedDateTime","utcUpdatedDateTime","utcDeletedDateTime") >= $1::timestamptz
 AND greatest("utcCreatedDateTime","utcUpdatedDateTime","utcDeletedDateTime") < $2::timestamptz
 UNION ALL
 SELECT "pinId",CASE WHEN "utcDeletedDateTime" IS NULL THEN 'favorite' ELSE 'unfavorite' END,1
 FROM "Favorite" WHERE greatest("utcCreatedDateTime","utcUpdatedDateTime","utcDeletedDateTime") >= $1
 AND greatest("utcCreatedDateTime","utcUpdatedDateTime","utcDeletedDateTime") < $2
 UNION ALL
 SELECT "pinId",CASE WHEN "utcDeletedDateTime" IS NULL THEN 'like' ELSE 'unlike' END,2
 FROM "Like" WHERE greatest("utcCreatedDateTime","utcUpdatedDateTime","utcDeletedDateTime") >= $1
 AND greatest("utcCreatedDateTime","utcUpdatedDateTime","utcDeletedDateTime") < $2
 UNION ALL
 SELECT "pinId",'view',3 FROM "PinView" WHERE "utcCreatedDateTime">=$1 AND "utcCreatedDateTime"<$2
)
SELECT DISTINCT ON (id) id,action,
 -- PinBaseCache repeats the same count for each medium and merchant.
 CASE WHEN action='view' THEN coalesce((SELECT "viewCount" FROM "PinBaseCache" WHERE id=changes.id LIMIT 1),
 (SELECT count(*)::int FROM "PinView" WHERE "pinId"=changes.id)) END AS "viewCount"
 FROM changes ORDER BY id,priority
