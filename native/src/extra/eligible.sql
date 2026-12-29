SELECT a.id, a."userId", a.kind, a.subject, a.label, a."pinId", a.threshold::float8, a.baseline, a.ref, a.xmin::text AS revision,
 u."localePreference",p.title
FROM "MoveAlert" a JOIN "User" u ON u.id=a."userId" AND u."utcDeletedDateTime" IS NULL
LEFT JOIN "Pin" p ON p.id=a."pinId"
WHERE a."utcDeletedDateTime" IS NULL
 AND (a."pinId" IS NULL OR (p.id IS NOT NULL AND p."utcDeletedDateTime" IS NULL))
 AND NOT EXISTS (SELECT FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN ((u.id,p."userId"),(p."userId",u.id)))
 AND NOT EXISTS (SELECT FROM "CompanyBlock" c WHERE c."userId"=u.id AND c."companyId"=p."companyId")
 AND (u.role='admin'
 OR EXISTS(SELECT FROM "PremiumSubscription" s WHERE s."userId"=u.id AND
 (s.status IN ('active','trialing','past_due') OR (s.status='canceled' AND s."currentPeriodEnd">now())))
 OR EXISTS(SELECT FROM "PrepaidPlan" x WHERE x."userId"=u.id AND x.plan IN ('premium','bundle') AND x."utcStartDateTime"<=now() AND x."utcEndDateTime">now()))
