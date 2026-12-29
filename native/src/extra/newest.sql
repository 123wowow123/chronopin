SELECT "p"."id", "p"."title", (SELECT "c"."name"::text FROM "PinTag" AS "c" WHERE "c"."pinId" = "p"."id" AND "c"."kind" = 'category' ORDER BY "c"."id" LIMIT 1) AS "category", (SELECT city FROM "PinAddressPlace" WHERE "pinId"="p"."id" LIMIT 1) AS city, "p"."utcStartDateTime", "p"."allDay", "p"."utcCreatedDateTime", "p"."sourceUrl",
        ARRAY(SELECT "r"."url" FROM "PinReference" AS "r" WHERE "r"."pinId" = "p"."id") AS "referenceUrls"
      FROM "Pin" AS "p"
      WHERE "p"."utcDeletedDateTime" IS NULL
        AND ($2::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "p"."id"), $2) >= $2 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "p"."id" AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))))
      ORDER BY "p"."utcCreatedDateTime" DESC, "p"."id" DESC
      LIMIT $1
