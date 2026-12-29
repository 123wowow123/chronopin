SELECT p.id, p.title, p."utcStartDateTime", p."parentId",
       c.name AS company, u."userName" AS author,
       COALESCE(lower(ltrim(u."userName"::text, '@')) = ANY($1::text[]), false) AS "editable",
       p."sourceUrl"
     FROM "Pin" p
     LEFT JOIN "Company" c ON c.id = p."companyId"
     LEFT JOIN "User" u ON u.id = p."userId"
     WHERE p."utcDeletedDateTime" IS NULL
       AND NOT p.id = ANY($2::int[])
       AND (
         EXISTS (SELECT 1 FROM "PinTag" pt WHERE pt."pinId" = p.id AND lower(pt.name) = 'predicted')
         OR (p."dateConfidence" = 'estimated' AND (
           EXISTS (SELECT 1 FROM "PinReference" pr WHERE pr."pinId" = p.id AND pr.url ~* '(kalshi\.com|polymarket\.(com|us))/')
           OR p."sourceUrl" ~* '(kalshi\.com|polymarket\.(com|us))/'
         ))
       )
       AND (NOT $4 OR p."parentId" IS NULL)
     ORDER BY "editable" DESC, (p."parentId" IS NULL) DESC, p.id DESC
     LIMIT $3
