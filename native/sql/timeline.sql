WITH "picked" ("id") AS MATERIALIZED (
      SELECT DISTINCT unnest(ARRAY(
      SELECT "p"."id"
      FROM "Pin" AS "p"
      WHERE ("p"."utcStartDateTime", "p"."id") {op} ($2::timestamptz, $3::integer)
        AND "p"."utcDeletedDateTime" IS NULL
        AND ($1::integer=0 OR (
            NOT EXISTS (SELECT FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN (($1,p."userId"),(p."userId",$1)))
            AND NOT EXISTS (SELECT FROM "PinNotInterested" ni WHERE ni."userId"=$1 AND ni."pinId"=p.id)
            AND NOT EXISTS (SELECT FROM "CompanyBlock" b WHERE b."userId"=$1 AND b."companyId"=p."companyId")
        ))
        AND ($4::timestamptz IS NULL OR ("p"."utcCreatedDateTime" >= $4 OR EXISTS (SELECT 1 FROM "PinUpdate" AS "pu" WHERE "pu"."pinId" = "p"."id" AND "pu"."utcCreatedDateTime" >= $4)))
        AND ("p"."id" = $10 OR (($6::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "p"."id"), $6) >= $6 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "p"."id" AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext)))) OR NOT EXISTS (
    SELECT 1 FROM "Pin" AS "dayPin"
    WHERE "dayPin"."utcDeletedDateTime" IS NULL AND "dayPin"."id" <> "p"."id"
      AND "dayPin"."utcStartDateTime" >= (date_trunc('day', "p"."utcStartDateTime" AT TIME ZONE CASE WHEN "p"."allDay" THEN 'UTC' ELSE $9::text END) AT TIME ZONE CASE WHEN "p"."allDay" THEN 'UTC' ELSE $9::text END) AND "dayPin"."utcStartDateTime" < ((date_trunc('day', "p"."utcStartDateTime" AT TIME ZONE CASE WHEN "p"."allDay" THEN 'UTC' ELSE $9::text END) + interval '1 day') AT TIME ZONE CASE WHEN "p"."allDay" THEN 'UTC' ELSE $9::text END)
      AND ($6::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "dayPin"."id"), $6) >= $6 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "dayPin"."id" AND ("pt"."name" = 'Predicted'::citext OR ("dayPin"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext)))))))
        AND NOT EXISTS (SELECT 1 FROM "CompanyHub" AS "ch" WHERE "ch"."pinId" = "p"."id")
        AND ($7::text IS NULL OR ST_DWithin("p"."location", $7::text::geography, $8::double precision))
        AND ("p"."id" = $10 OR NOT EXISTS (
    SELECT 1 FROM "PinTagView" AS "snt"
      INNER JOIN "User" AS "snu" ON "snu"."id" = $1::integer
        AND "snu"."locationLatitude" IS NOT NULL AND "snu"."locationLongitude" IS NOT NULL
    WHERE "snt"."pinId" = "p"."id" AND "snt"."name" = 'Seasonal'::citext
      AND "p"."location" IS NOT NULL
      AND NOT ST_DWithin("p"."location", ST_SetSRID(ST_MakePoint("snu"."locationLongitude", "snu"."locationLatitude"), 4326)::geography, 250000))) AND ("p"."id" = $10 OR (NOT EXISTS (SELECT 1 FROM "PinTag" AS "restaurantTag" WHERE "restaurantTag"."pinId" = "p"."id" AND "restaurantTag"."name" = ANY(ARRAY['Restaurant', 'Restaurants', 'Restaurant Opening', 'Restaurant Special', 'Top Restaurants']::citext[])) OR NOT EXISTS (
    SELECT 1 FROM "Pin" AS "timelineOther"
    WHERE "timelineOther"."utcDeletedDateTime" IS NULL
      AND "timelineOther"."utcStartDateTime" >= "p"."utcStartDateTime" - interval '2 days'
      AND "timelineOther"."utcStartDateTime" < "p"."utcStartDateTime" + interval '2 days'
      AND (CASE WHEN "timelineOther"."allDay" THEN "timelineOther"."utcStartDateTime" AT TIME ZONE 'UTC' ELSE "timelineOther"."utcStartDateTime" AT TIME ZONE $9::text END)::date = (CASE WHEN "p"."allDay" THEN "p"."utcStartDateTime" AT TIME ZONE 'UTC' ELSE "p"."utcStartDateTime" AT TIME ZONE $9::text END)::date
      AND NOT EXISTS (SELECT 1 FROM "PinTag" AS "restaurantTag" WHERE "restaurantTag"."pinId" = "timelineOther"."id" AND "restaurantTag"."name" = ANY(ARRAY['Restaurant', 'Restaurants', 'Restaurant Opening', 'Restaurant Special', 'Top Restaurants']::citext[]))
      AND ($4::timestamptz IS NULL OR ("timelineOther"."utcCreatedDateTime" >= $4 OR EXISTS (SELECT 1 FROM "PinUpdate" AS "pu" WHERE "pu"."pinId" = "timelineOther"."id" AND "pu"."utcCreatedDateTime" >= $4))) AND ($6::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "timelineOther"."id"), $6) >= $6 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "timelineOther"."id" AND ("pt"."name" = 'Predicted'::citext OR ("timelineOther"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext)))) AND ($7::text IS NULL OR ST_DWithin("timelineOther"."location", $7::text::geography, $8::double precision))
  )))
      ORDER BY "p"."utcStartDateTime" {order}, "p"."id" {order}
      LIMIT $5))
    ),
