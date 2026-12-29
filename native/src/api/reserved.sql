WITH "hits" AS (
        SELECT DISTINCT "Pin"."id",
          "Pin"."dateConfidence"::text AS "level",
          width_bucket((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "Pin"."id"), $3::integer[]) AS "band"
        FROM "Pin"
        WHERE "Pin"."utcDeletedDateTime" IS NULL AND ($6::integer[] IS NULL OR "Pin"."id"=ANY($6))
          AND ($1::timestamptz IS NULL OR ("Pin"."utcCreatedDateTime" >= $1 OR EXISTS (SELECT 1 FROM "PinUpdate" AS "pu" WHERE "pu"."pinId" = "Pin"."id" AND "pu"."utcCreatedDateTime" >= $1)))
          AND ($2::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "Pin"."id"), $2) >= $2 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "Pin"."id" AND ("pt"."name" = 'Predicted'::citext OR ("Pin"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))))
      )
      SELECT 'tag' AS "field", "tg"."name"::text AS "value", COUNT(DISTINCT "hits"."id")::integer AS "count"
      FROM "hits"
        INNER JOIN "PinTagView" AS "tg" ON "tg"."pinId" = "hits"."id" AND ("tg"."kind" = 'reserved' OR "tg"."name" IN ('Proposed'::citext, 'In Progress'::citext, 'Completed'::citext, 'Withdrawn'::citext, 'Rumor'::citext, 'Seasonal'::citext)) AND "tg"."name" <> 'Predicted'::citext
      GROUP BY "tg"."name"
      UNION ALL
      SELECT 'tag' AS "field", 'Predicted' AS "value", COUNT(DISTINCT "hits"."id")::integer AS "count"
      FROM "hits"
      WHERE EXISTS (
        SELECT 1 FROM "PinTagView" AS "pt"
        WHERE "pt"."pinId" = "hits"."id"
          AND ("pt"."name" = 'Predicted'::citext OR ("hits"."level" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))
      )
      UNION ALL
      SELECT 'tag', 'New', COUNT(*)::integer FROM "hits" INNER JOIN "Pin" AS "np" ON "np"."id" = "hits"."id" WHERE "np"."utcCreatedDateTime" >= $4::timestamptz
      UNION ALL
      SELECT 'tag', 'Updated', COUNT(*)::integer FROM "hits"
      WHERE EXISTS (SELECT 1 FROM "PinUpdate" AS "u" WHERE "u"."pinId" = "hits"."id" AND "u"."utcCreatedDateTime" >= $5::timestamptz)
      UNION ALL
      SELECT 'mw', "floor"."value", COUNT(*)::integer
      FROM "hits" INNER JOIN "PinPower" AS "pw" ON "pw"."pinId" = "hits"."id"
        INNER JOIN (VALUES ('>=100', 100), ('>=500', 500), ('>=1gw', 1000)) AS "floor" ("value", "min") ON "pw"."megawatts" >= "floor"."min"
      GROUP BY "floor"."value"
      UNION ALL
      SELECT 'power', "pk"."kind", COUNT(*)::integer
      FROM "hits" INNER JOIN "PinPower" AS "pk" ON "pk"."pinId" = "hits"."id"
      GROUP BY "pk"."kind"
      UNION ALL
      SELECT 'energy', "floor"."value", COUNT(*)::integer
      FROM "hits" INNER JOIN "PinEnergy" AS "en" ON "en"."pinId" = "hits"."id"
        INNER JOIN (VALUES ('>=1twh', 1000), ('>=10twh', 10000)) AS "floor" ("value", "min") ON "en"."gwh" >= "floor"."min"
      GROUP BY "floor"."value"
      UNION ALL
      SELECT 'cost', "floor"."value", COUNT(*)::integer
      FROM "hits" INNER JOIN "Pin" AS "cp" ON "cp"."id" = "hits"."id" AND "cp"."price" > 0
        INNER JOIN (VALUES ('>=1b', 1000000000), ('>=10b', 10000000000)) AS "floor" ("value", "min") ON (CASE coalesce("cp"."priceCurrency", 'USD') WHEN 'USD' THEN "cp"."price"::numeric WHEN 'EUR' THEN "cp"."price"::numeric / 0.92 WHEN 'GBP' THEN "cp"."price"::numeric / 0.78 WHEN 'JPY' THEN "cp"."price"::numeric / 150 WHEN 'CNY' THEN "cp"."price"::numeric / 7.2 WHEN 'INR' THEN "cp"."price"::numeric / 84 WHEN 'KRW' THEN "cp"."price"::numeric / 1350 WHEN 'AUD' THEN "cp"."price"::numeric / 1.5 WHEN 'CAD' THEN "cp"."price"::numeric / 1.37 WHEN 'NZD' THEN "cp"."price"::numeric / 1.65 WHEN 'HKD' THEN "cp"."price"::numeric / 7.8 WHEN 'SGD' THEN "cp"."price"::numeric / 1.34 WHEN 'SAR' THEN "cp"."price"::numeric / 3.75 WHEN 'AED' THEN "cp"."price"::numeric / 3.67 WHEN 'THB' THEN "cp"."price"::numeric / 35 WHEN 'RUB' THEN "cp"."price"::numeric / 90 WHEN 'BRL' THEN "cp"."price"::numeric / 5.5 WHEN 'MYR' THEN "cp"."price"::numeric / 4.4 WHEN 'IDR' THEN "cp"."price"::numeric / 15800 WHEN 'VND' THEN "cp"."price"::numeric / 25000 WHEN 'MXN' THEN "cp"."price"::numeric / 18 WHEN 'SEK' THEN "cp"."price"::numeric / 10.5 WHEN 'NOK' THEN "cp"."price"::numeric / 10.7 WHEN 'DKK' THEN "cp"."price"::numeric / 6.9 WHEN 'CHF' THEN "cp"."price"::numeric / 0.88 WHEN 'TRY' THEN "cp"."price"::numeric / 34 WHEN 'ILS' THEN "cp"."price"::numeric / 3.7 WHEN 'TWD' THEN "cp"."price"::numeric / 32 WHEN 'PHP' THEN "cp"."price"::numeric / 57 END) >= "floor"."min"
      GROUP BY "floor"."value"
      UNION ALL
      SELECT 'confidence', "level", COUNT(*)::integer FROM "hits" WHERE "level" IS NOT NULL GROUP BY "level"
      UNION ALL
      SELECT 'band', "band"::text, COUNT(*)::integer FROM "hits" WHERE "band" IS NOT NULL GROUP BY "band"
