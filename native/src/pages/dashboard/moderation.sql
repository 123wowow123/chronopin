-- One decision per item, regardless of how many reasons were selected.
-- The only message text and media an admin can see are the report snapshots.
SELECT 'comment' AS kind, c.id AS item, c."pinId" AS pin, p.title::text AS title,
       u."userName"::text AS author, (c."utcCreatedDateTime" AT TIME ZONE 'UTC')::date AS created,
       c.text::text AS content, count(*) AS reports, max(r."utcCreatedDateTime") AS latest,
       count(*) >= 10 AS hidden, jsonb_agg(r.reason) AS reasons,
       NULL::jsonb AS notes, NULL::jsonb AS images, NULL::jsonb AS recipients, false AS unsent
FROM "CommentReport" r JOIN "Comment" c ON c.id=r."commentId"
JOIN "Pin" p ON p.id=c."pinId" LEFT JOIN "User" u ON u.id=c."userId"
WHERE r."utcDismissedDateTime" IS NULL AND c."utcDeletedDateTime" IS NULL
GROUP BY c.id,p.title,u."userName"
UNION ALL
SELECT 'message', m.id, NULL, NULL, s."userName"::text, (m."utcCreatedDateTime" AT TIME ZONE 'UTC')::date,
       (array_agg(r.body ORDER BY r."utcCreatedDateTime" DESC,r."userId"))[1],
       count(*), max(r."utcCreatedDateTime"), false, jsonb_agg(r.reason), NULL,
       jsonb_agg(r.images ORDER BY r."utcCreatedDateTime" DESC,r."userId")->0,
       jsonb_agg(u."userName" ORDER BY r."userId"), m."utcUnsentDateTime" IS NOT NULL
FROM "MessageReport" r JOIN "Message" m ON m.id=r."messageId"
LEFT JOIN "User" s ON s.id=m."senderId" LEFT JOIN "User" u ON u.id=r."userId"
WHERE r."utcDismissedDateTime" IS NULL
GROUP BY m.id,s."userName"
UNION ALL
SELECT 'photo', f.id, f."pinId", p.title::text, u."userName"::text,
       (f."utcCreatedDateTime" AT TIME ZONE 'UTC')::date, f.caption,
       count(*), max(r."utcCreatedDateTime"), f.status='hidden', jsonb_agg(r.reason),
       jsonb_agg(r.note ORDER BY r."utcCreatedDateTime") FILTER (WHERE r.note IS NOT NULL),
       jsonb_build_array(f."blobName"), NULL, false
FROM "PinPhotoFlag" r JOIN "PinPhoto" f ON f.id=r."photoId"
JOIN "Pin" p ON p.id=f."pinId" JOIN "User" u ON u.id=f."userId"
WHERE r."utcResolvedDateTime" IS NULL AND f."utcDeletedDateTime" IS NULL
GROUP BY f.id,p.title,u."userName"
