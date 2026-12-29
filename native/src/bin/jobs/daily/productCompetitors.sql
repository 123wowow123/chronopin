SELECT to_jsonb(x) FROM (
SELECT p."id", p."title", p."productName", p."utcStartDateTime" AS "start", u."userName" AS "author",
       (SELECT count(*) FROM "PinCompetitor" c WHERE c."pinId" = p."id") AS "rivals"
     FROM "Pin" p LEFT JOIN "User" u ON u."id" = p."userId"
     WHERE p."utcDeletedDateTime" IS NULL AND NOT p.id=ANY($1::int[])
       AND EXISTS (SELECT 1 FROM "PinTag" t WHERE t."pinId" = p."id" AND t."name" IN ('Announced', 'Released'))
       AND NOT EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "p"."id" AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext)))
       AND ((SELECT count(*) FROM "PinCompetitor" c WHERE c."pinId" = p."id") < 2
            OR EXISTS (SELECT 1 FROM "PinCompetitor" c WHERE c."pinId" = p."id" AND (c."sourceUrl" IS NULL OR c."competitorPinId" IS NULL)))
     ORDER BY (SELECT count(*) FROM "PinCompetitor" c WHERE c."pinId" = p."id"), p."utcStartDateTime" DESC
) x
