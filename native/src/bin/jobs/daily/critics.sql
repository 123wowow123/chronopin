SELECT p."id" AS "pinId", p."title", p."sourceUrl" FROM "Pin" p
     WHERE p."utcDeletedDateTime" IS NULL AND p."utcStartDateTime" <= now() AND NOT (p."id" = ANY($1::int[]))
       AND EXISTS (SELECT 1 FROM "PinTag" t WHERE t."pinId" = p."id" AND t."name" IN ('Gaming','Movie','TV','Music','Computing','Fashion'))
       AND NOT EXISTS (SELECT 1 FROM "PinCriticReview" c WHERE c."pinId" = p."id")
     ORDER BY p."utcStartDateTime" DESC, p."id" LIMIT $2
