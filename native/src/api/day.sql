SELECT "p"."utcStartDateTime", "p"."allDay"
      FROM "Pin" AS "p"
      WHERE "p"."utcStartDateTime" >= $1::timestamptz AND "p"."utcStartDateTime" < $2::timestamptz
        AND "p"."utcDeletedDateTime" IS NULL
        AND ($3::timestamptz IS NULL OR ("p"."utcCreatedDateTime" >= $3 OR EXISTS (SELECT 1 FROM "PinUpdate" AS "pu" WHERE "pu"."pinId" = "p"."id" AND "pu"."utcCreatedDateTime" >= $3)))
        AND (($4::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "p"."id"), $4) >= $4 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "p"."id" AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext)))) OR NOT EXISTS (
    SELECT 1 FROM "Pin" AS "dayPin"
    WHERE "dayPin"."utcDeletedDateTime" IS NULL AND "dayPin"."id" <> "p"."id"
      AND "dayPin"."utcStartDateTime" >= (date_trunc('day', "p"."utcStartDateTime" AT TIME ZONE CASE WHEN "p"."allDay" THEN 'UTC' ELSE $7::text END) AT TIME ZONE CASE WHEN "p"."allDay" THEN 'UTC' ELSE $7::text END) AND "dayPin"."utcStartDateTime" < ((date_trunc('day', "p"."utcStartDateTime" AT TIME ZONE CASE WHEN "p"."allDay" THEN 'UTC' ELSE $7::text END) + interval '1 day') AT TIME ZONE CASE WHEN "p"."allDay" THEN 'UTC' ELSE $7::text END)
      AND ($4::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "dayPin"."id"), $4) >= $4 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "dayPin"."id" AND ("pt"."name" = 'Predicted'::citext OR ("dayPin"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))))))
        AND NOT EXISTS (SELECT 1 FROM "CompanyHub" AS "ch" WHERE "ch"."pinId" = "p"."id")
        AND ($5::text IS NULL OR ST_DWithin("p"."location", $5::geography, $6::double precision))
        AND (NOT EXISTS (SELECT 1 FROM "PinTag" AS "restaurantTag" WHERE "restaurantTag"."pinId" = "p"."id" AND "restaurantTag"."name" = ANY(ARRAY['Restaurant', 'Restaurants', 'Restaurant Opening', 'Restaurant Special', 'Top Restaurants']::citext[])) OR NOT EXISTS (
    SELECT 1 FROM "Pin" AS "timelineOther"
    WHERE "timelineOther"."utcDeletedDateTime" IS NULL
      AND "timelineOther"."utcStartDateTime" >= "p"."utcStartDateTime" - interval '2 days'
      AND "timelineOther"."utcStartDateTime" < "p"."utcStartDateTime" + interval '2 days'
      AND (CASE WHEN "timelineOther"."allDay" THEN "timelineOther"."utcStartDateTime" AT TIME ZONE 'UTC' ELSE "timelineOther"."utcStartDateTime" AT TIME ZONE $7::text END)::date = (CASE WHEN "p"."allDay" THEN "p"."utcStartDateTime" AT TIME ZONE 'UTC' ELSE "p"."utcStartDateTime" AT TIME ZONE $7::text END)::date
      AND NOT EXISTS (SELECT 1 FROM "PinTag" AS "restaurantTag" WHERE "restaurantTag"."pinId" = "timelineOther"."id" AND "restaurantTag"."name" = ANY(ARRAY['Restaurant', 'Restaurants', 'Restaurant Opening', 'Restaurant Special', 'Top Restaurants']::citext[]))
      AND ($3::timestamptz IS NULL OR ("timelineOther"."utcCreatedDateTime" >= $3 OR EXISTS (SELECT 1 FROM "PinUpdate" AS "pu" WHERE "pu"."pinId" = "timelineOther"."id" AND "pu"."utcCreatedDateTime" >= $3))) AND ($4::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "timelineOther"."id"), $4) >= $4 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "timelineOther"."id" AND ("pt"."name" = 'Predicted'::citext OR ("timelineOther"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext)))) AND ($5::text IS NULL OR ST_DWithin("timelineOther"."location", $5::geography, $6::double precision))
  ))
