SELECT "p"."id", "p"."title", "p"."address", ARRAY(SELECT "c"."name"::text FROM "PinTag" AS "c" WHERE "c"."pinId" = "p"."id" AND "c"."kind" = 'category' ORDER BY "c"."id") AS "categories", "p"."allDay",
    "p"."utcStartDateTime", "p"."utcEndDateTime", "p"."utcCreatedDateTime",
    ST_Y("p"."location"::geometry) AS "latitude",
    ST_X("p"."location"::geometry) AS "longitude",
    "p"."price", "p"."priceCurrency", "p"."sourceUrl",
    (SELECT "bt"."name"::text FROM "PinTag" AS "bt" WHERE "bt"."pinId" = "p"."id" AND "bt"."name" IN ('Proposed', 'In Progress', 'Completed', 'Withdrawn') LIMIT 1) AS "buildStatus",
    (SELECT "pw"."megawatts"::float8 FROM "PinPower" AS "pw" WHERE "pw"."pinId" = "p"."id") AS "megawatts",
    (SELECT "pw"."kind" FROM "PinPower" AS "pw" WHERE "pw"."pinId" = "p"."id") AS "powerKind",
    "dc"."waterGallonsPerDay"::float8 AS "waterGallonsPerDay",
    COALESCE("dc"."chips"::float8, round("dc"."h100Equivalents")::float8) AS "chips",
    "dc"."acres"::float8 AS "acres",
    "dc"."sqft"::float8 AS "sqft",
    "dc"."generators"::float8 AS "generators",
    "p"."marketVolume"::float8 AS "marketVolume", "p"."episodeCount",
    (SELECT round(avg("r"."score" / NULLIF("r"."scoreMax", 0) * 100))::float8 FROM "PinRating" AS "r" WHERE "r"."pinId" = "p"."id") AS "ratingPercent",
    (SELECT "e"."lowPrice"::float8 FROM "PinEventInfo" AS "e" WHERE "e"."pinId" = "p"."id" AND "e"."priceCurrency" = 'USD' AND "e"."lowPrice" > 0) AS "ticketLowUsd",

  (SELECT COALESCE(json_agg(json_build_object(
            'type', "m"."type",
            'thumbName', "m"."thumbName",
            'originalUrl', "m"."originalUrl"
          ) ORDER BY "pm"."weight" DESC, "m"."id"), '[]'::json)
   FROM "PinMedium" AS "pm"
     JOIN "Medium" AS "m" ON "m"."id" = "pm"."mediumId"
   WHERE "pm"."pinId" = "p"."id" AND "pm"."utcDeletedDateTime" IS NULL) AS "media"
  FROM "Pin" AS "p"
    LEFT JOIN "PinDatacenter" AS "dc" ON "dc"."pinId" = "p"."id"
      WHERE "p"."location" IS NOT NULL
        AND "p"."utcDeletedDateTime" IS NULL
        AND ($1::timestamptz IS NULL OR "p"."utcStartDateTime" >= $1)
        AND ($2::timestamptz IS NULL OR "p"."utcStartDateTime" <= $2)
        AND ($3::timestamptz IS NULL OR ("p"."utcCreatedDateTime" >= $3 OR EXISTS (SELECT 1 FROM "PinUpdate" AS "pu" WHERE "pu"."pinId" = "p"."id" AND "pu"."utcCreatedDateTime" >= $3)))
        AND (NOT $6::boolean OR (
          EXISTS (SELECT 1 FROM "PinTag" AS "t" WHERE "t"."pinId" = "p"."id" AND "t"."name" = 'Food' AND "t"."kind" = 'category')
          AND EXISTS (SELECT 1 FROM "PinTag" AS "t" WHERE "t"."pinId" = "p"."id" AND "t"."name" IN ('Restaurant Opening', 'Restaurant', 'Restaurants'))))
        AND ($5::integer IS NULL OR "p"."id" IN (SELECT "Favorites"."pinId" FROM "Favorite" AS "Favorites"
       WHERE "Favorites"."utcDeletedDateTime" IS NULL AND "Favorites"."userId" = $5
       UNION
       SELECT "p"."id" FROM "CompanyFollow" AS "cf"
         INNER JOIN "Pin" AS "p" ON "p"."companyId" = "cf"."companyId" AND "p"."utcDeletedDateTime" IS NULL
         INNER JOIN "PinTagView" AS "pt" ON "pt"."pinId" = "p"."id"
           AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))
       WHERE "cf"."utcDeletedDateTime" IS NULL AND "cf"."userId" = $5))
        AND ($4::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "p"."id"), $4) >= $4 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "p"."id" AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))))
        AND ($7::integer[] IS NULL OR "p"."id" = ANY($7))
        AND ($8::double precision IS NULL OR ST_DWithin("p"."location", ST_SetSRID(ST_MakePoint($8,$9::double precision),4326)::geography,160934.4))
      ORDER BY "p"."utcStartDateTime", "p"."id"
