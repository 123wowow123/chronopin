SELECT u.id, u."userName"::text AS handle, u.role, u.provider, u.email::text AS email,
       concat_ws(' ', u."firstName",u."lastName") AS name,
       u."utcCreatedDateTime" AT TIME ZONE 'UTC' AS joined,
       u."emailVerifiedDateTime" IS NOT NULL AS verified,
       coalesce(p.created,0) AS created, p.latest,
       coalesce(v.viewed,0) AS viewed, coalesce(r.received,0) AS received
FROM "User" u
LEFT JOIN (
    SELECT "userId", count(*) AS created, (max("utcCreatedDateTime") AT TIME ZONE 'UTC')::date AS latest
    FROM "Pin" WHERE "utcDeletedDateTime" IS NULL GROUP BY "userId"
) p ON p."userId"=u.id
LEFT JOIN (
    SELECT viewer,count(*) AS viewed FROM "PinView" WHERE viewer LIKE 'u:%' GROUP BY viewer
) v ON v.viewer='u:' || u.id
LEFT JOIN (
    SELECT p."userId",count(*) AS received FROM "PinView" v JOIN "Pin" p ON p.id=v."pinId"
    WHERE p."utcDeletedDateTime" IS NULL GROUP BY p."userId"
) r ON r."userId"=u.id
WHERE u."utcDeletedDateTime" IS NULL
  AND ($4::date IS NULL OR u."utcCreatedDateTime" >= ($4::date::timestamp AT TIME ZONE 'UTC'))
  AND ($5::date IS NULL OR u."utcCreatedDateTime" < (($5::date + 1)::timestamp AT TIME ZONE 'UTC'))
