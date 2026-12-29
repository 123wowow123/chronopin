SELECT to_jsonb(x) FROM (
SELECT p."id", p."title", p."productName", p."utcStartDateTime" AS "start",
       (SELECT count(*) FROM "PinSales" s WHERE s."pinId" = p."id") AS "n",
       (SELECT max(s."asOf") FROM "PinSales" s WHERE s."pinId" = p."id") AS "newest",
       (SELECT max(s."createdAt") FROM "PinSales" s WHERE s."pinId" = p."id") AS "checked"
     FROM "Pin" p
     WHERE p."utcDeletedDateTime" IS NULL AND NOT p.id=ANY($1::int[])
       AND (EXISTS (SELECT 1 FROM "PinSales" s WHERE s."pinId" = p."id")
         OR (EXISTS (SELECT 1 FROM "PinTag" t WHERE t."pinId" = p."id" AND t."name" = 'Released')
             AND NOT EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "p"."id" AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext)))
             AND p."utcStartDateTime" BETWEEN now() - interval '120 days' AND now()))
) x
