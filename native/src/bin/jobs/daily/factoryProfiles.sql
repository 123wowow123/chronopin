SELECT to_jsonb(x) FROM (
SELECT p."id", p."title", p."utcStartDateTime" AS "start", p."price", p."priceCurrency", p."sourceUrl", u."userName" AS "author",
       (SELECT string_agg(t."name", ', ') FROM "PinTag" t WHERE t."pinId" = p."id" AND t."name" IN ('Proposed', 'In Progress', 'Completed')) AS "status"
     FROM "Pin" p LEFT JOIN "User" u ON u."id" = p."userId"
     WHERE p."utcDeletedDateTime" IS NULL AND NOT p.id=ANY($1::int[])
       AND NOT EXISTS (SELECT 1 FROM "PinFactory" f WHERE f."pinId" = p."id")
       AND NOT EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "p"."id" AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext)))
       AND (
         (EXISTS (SELECT 1 FROM "PinTag" t WHERE t."pinId" = p."id" AND t."name" IN ('Manufacturing', 'Factory'))
           AND (p."price" IS NOT NULL OR EXISTS (SELECT 1 FROM "PinTag" t WHERE t."pinId" = p."id" AND t."name" IN ('Proposed', 'In Progress', 'Completed'))))
         OR (p."price" IS NOT NULL AND EXISTS (SELECT 1 FROM "PinTag" t WHERE t."pinId" = p."id" AND t."name" IN ('Proposed', 'In Progress', 'Completed')))
       )
     ORDER BY p."utcStartDateTime" DESC
) x
