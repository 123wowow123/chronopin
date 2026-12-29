SELECT
       count(*)::int AS total,
       count(*) FILTER (WHERE p."parentId" IS NULL)::int AS unthreaded
     FROM "Pin" p
     WHERE p."utcDeletedDateTime" IS NULL
       AND (
         EXISTS (SELECT 1 FROM "PinTag" pt WHERE pt."pinId" = p.id AND lower(pt.name) = 'predicted')
         OR (p."dateConfidence" = 'estimated' AND (
           EXISTS (SELECT 1 FROM "PinReference" pr WHERE pr."pinId" = p.id AND pr.url ~* '(kalshi\.com|polymarket\.(com|us))/')
           OR p."sourceUrl" ~* '(kalshi\.com|polymarket\.(com|us))/'
         ))
       )
