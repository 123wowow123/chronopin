SELECT to_jsonb(x) FROM (
SELECT p."id", p."title", p."utcStartDateTime" AS "start", u."userName" AS "author",
       EXISTS (SELECT 1 FROM "PinLlmPerf" x WHERE x."pinId" = p."id") AS "hasLlm",
       EXISTS (SELECT 1 FROM "PinVideoPerf" x WHERE x."pinId" = p."id") AS "hasVideo",
       EXISTS (SELECT 1 FROM "PinPerf" x WHERE x."pinId" = p."id"
         AND (jsonb_array_length(x."charts") > 0 OR jsonb_array_length(x."tables") > 0)) AS "hasTables",
       EXISTS (SELECT 1 FROM "PinMedium" pm JOIN "Medium" m ON m."id" = pm."mediumId"
         WHERE pm."pinId" = p."id" AND pm."utcDeletedDateTime" IS NULL
           AND m."type" = '1') AS "hasImage",
       EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "p"."id" AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))) AS "predicted"
     FROM "Pin" p LEFT JOIN "User" u ON u."id" = p."userId"
     WHERE p."utcDeletedDateTime" IS NULL AND NOT p.id=ANY($1::int[]) AND p."utcStartDateTime" <= now()
       AND EXISTS (SELECT 1 FROM "PinTag" t WHERE t."pinId" = p."id" AND t."name" = 'AI Models')
     ORDER BY p."utcStartDateTime" DESC
) x
