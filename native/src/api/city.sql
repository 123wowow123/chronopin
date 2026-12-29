SELECT "pp"."city" AS "name", "pp"."country", count(*) AS "count",
           percentile_cont(0.5) WITHIN GROUP (ORDER BY "pp"."lat") AS "lat", percentile_cont(0.5) WITHIN GROUP (ORDER BY "pp"."lon") AS "lon"
         FROM "PinAddressPlace" AS "pp"
         JOIN "Pin" ON "Pin"."id" = "pp"."pinId"
       WHERE "Pin"."utcDeletedDateTime" IS NULL
         AND ($1::timestamptz IS NULL OR ("Pin"."utcCreatedDateTime" >= $1 OR EXISTS (SELECT 1 FROM "PinUpdate" AS "pu" WHERE "pu"."pinId" = "Pin"."id" AND "pu"."utcCreatedDateTime" >= $1)))
         AND ($2::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "Pin"."id"), $2) >= $2 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "Pin"."id" AND ("pt"."name" = 'Predicted'::citext OR ("Pin"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext)))) AND "pp"."city" IS NOT NULL
         GROUP BY "pp"."city", "pp"."country" ORDER BY count(*) DESC, "pp"."city" LIMIT $3
