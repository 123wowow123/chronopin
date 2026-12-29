SELECT "p"."id", "p"."title",
         (SELECT "c"."name"::text FROM "PinTag" AS "c" WHERE "c"."pinId" = "p"."id" AND "c"."kind" = 'category' ORDER BY "c"."id" LIMIT 1) AS "category",
         (SELECT city FROM "PinAddressPlace" WHERE "pinId"="p"."id" LIMIT 1) AS city, "p"."utcStartDateTime", "p"."allDay", "t"."views", "t"."previousViews",
         (SELECT COUNT(*)::integer FROM "PinView" AS "total" WHERE "total"."pinId" = "p"."id") AS "viewCount"
       FROM (
         SELECT "pinId",
           COUNT(*) FILTER (WHERE "day" > (now() AT TIME ZONE 'UTC')::date - $1::integer)::integer AS "views",
           COUNT(*) FILTER (WHERE "day" <= (now() AT TIME ZONE 'UTC')::date - $1::integer)::integer AS "previousViews"
         FROM "PinView"
         WHERE "day" > (now() AT TIME ZONE 'UTC')::date - 2 * $1::integer
         GROUP BY "pinId"
       ) AS "t"
         JOIN "Pin" AS "p" ON "p"."id" = "t"."pinId" AND "p"."utcDeletedDateTime" IS NULL
       WHERE "t"."views" > "t"."previousViews"
         AND ($3::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "p"."id"), $3) >= $3 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "p"."id" AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))))
       ORDER BY "t"."views" DESC, "t"."views" - "t"."previousViews" DESC, "p"."id" DESC
       LIMIT $2
