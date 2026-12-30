    "per_pin" AS MATERIALIZED (
      SELECT
        "pk"."id",
        (SELECT "pc"."score" FROM "PinConfidence" AS "pc" WHERE "pc"."pinId" = "pk"."id") AS "confidenceScore",
        (SELECT max("u"."utcCreatedDateTime") FROM "PinUpdate" AS "u" WHERE "u"."pinId" = "pk"."id") AS "utcLastUpdateDateTime",
        (EXISTS (SELECT 1 FROM "ProductBlurb" AS "b" WHERE "b"."pinId" = "pk"."id") OR EXISTS (SELECT 1 FROM "PinTag" AS "t" WHERE "t"."pinId" = "pk"."id" AND "t"."name" = 'Top Restaurants')) AS "curated",
  (SELECT COALESCE(json_agg(json_build_object(
            'url', "r"."url",
            'confidence', "r"."confidence",
            'publishedDate', to_char("r"."publishedDate", 'YYYY-MM-DD'),
            'utcCreatedDateTime', "r"."utcCreatedDateTime"
          ) ORDER BY "r"."id"), '[]'::json)
   FROM "PinReference" AS "r"
   WHERE "r"."pinId" = "pk"."id") AS "references",
        (SELECT COUNT(*)::integer FROM "PinImpression" AS "i" WHERE "i"."pinId" = "pk"."id") AS "impressionCount",
        "c"."marketCap"::double precision AS "companyMarketCap",
        "mi"."weight"::integer AS "marketImpact",
        "mi"."reason" AS "marketImpactReason",
        "mi"."assets" AS "marketImpactAssets",
        EXISTS (SELECT 1 FROM "Favorite" AS "f"
                WHERE "f"."userId" = $1 AND "f"."pinId" = "pk"."id" AND "f"."utcDeletedDateTime" IS NULL) AS "hasFavorite",
        EXISTS (SELECT 1 FROM "Like" AS "l"
                WHERE "l"."userId" = $1 AND "l"."pinId" = "pk"."id" AND "l"."utcDeletedDateTime" IS NULL) AS "hasLike",
        (SELECT jsonb_object_agg("r"."reaction", "r"."n")
           FROM (SELECT "lr"."reaction", COUNT(*)::integer AS "n" FROM "Like" AS "lr"
                 WHERE "lr"."pinId" = "pk"."id" AND "lr"."utcDeletedDateTime" IS NULL
                 GROUP BY "lr"."reaction") AS "r") AS "reactions",
        (SELECT "mr"."reaction" FROM "Like" AS "mr"
   WHERE "mr"."userId" = $1 AND "mr"."pinId" = "pk"."id" AND "mr"."utcDeletedDateTime" IS NULL) AS "myReaction"
      FROM "picked" AS "pk"
      JOIN "Pin" AS "pr" ON "pr"."id" = "pk"."id"
      LEFT JOIN "Company" AS "c" ON "c"."id" = "pr"."companyId"
      LEFT JOIN "PinMarketImpact" AS "mi" ON "mi"."pinId" = "pk"."id"
    )
    SELECT
  "Pin"."id",
  "Pin"."parentId",
  "Pin"."title",
  "Pin"."description",
  "Pin"."sourceUrl",
  "Pin"."address",
  "Pin"."latitude",
  "Pin"."longitude",
  "Pin"."priceLowerBound",
  "Pin"."priceUpperBound",
  "Pin"."price",
  "Pin"."priceCurrency",
  "Pin"."tip",
  "Pin"."dateConfidence",
  "Pin"."dateConfidenceReasoning",
  "Pin"."companyId",
  "Pin"."company",
  "Pin"."companyWikiUrl",
  "Pin"."companyLogoUrl",
  "Pin"."categories",
  "Pin"."utcStartDateTime",
  "Pin"."utcEndDateTime",
  "Pin"."sourceStartDateTime",
  "Pin"."sourceEndDateTime",
  "Pin"."originalStartDate",
  "Pin"."delayReasoning",
  "Pin"."episodeCount",
  "Pin"."episodeStatus",
  "Pin"."marketVolume",
  "Pin"."allDay",
  "Pin"."userId",
  "Pin"."utcCreatedDateTime",
  "Pin"."utcUpdatedDateTime",
  "Pin"."favoriteCount",
  "Pin"."likeCount",
  "Pin"."rootThread",
  "Pin"."ratings",
  "Pin"."stocks",
  "Pin"."tags",
  "Pin"."viewCount",
  "Pin"."duplicateGroup",
  "Pin"."Media.id",
  "Pin"."Media.thumbName",
  "Pin"."Media.thumbWidth",
  "Pin"."Media.thumbHeight",
  "Pin"."Media.originalUrl",
  "Pin"."Media.originalWidth",
  "Pin"."Media.originalHeight",
  -- Older imports may contain a label in this text field. One unknown
  -- medium must not break every card on the page.
  CASE WHEN "Pin"."Media.type" = 'image' THEN 1
       WHEN pg_input_is_valid("Pin"."Media.type", 'integer') THEN "Pin"."Media.type"::integer
  END AS "Media.type",
  "Pin"."Media.authorName",
  "Pin"."Media.authorUrl",
  "Pin"."Media.html",
  "Pin"."User.userName",
  "Pin"."User.pictureUrl",
  "Pin"."Merchant.id",
  "Pin"."Merchant.label",
  "Pin"."Merchant.url",
  "Pin"."Merchant.price",
      "per_pin"."utcLastUpdateDateTime",
      "per_pin"."curated",
      "per_pin"."confidenceScore",
      "per_pin"."references",
      "per_pin"."impressionCount",
      "per_pin"."companyMarketCap",
      "per_pin"."marketImpact",
      "per_pin"."marketImpactReason",
      "per_pin"."marketImpactAssets",
      "per_pin"."hasFavorite",
      "per_pin"."hasLike",
      "per_pin"."reactions",
      "per_pin"."myReaction"
    FROM "PinBaseCache" AS "Pin"
    JOIN "per_pin" ON "per_pin"."id" = "Pin"."id"
    WHERE "Pin"."id" = ANY(ARRAY(SELECT "id" FROM "picked"))
    ORDER BY "Pin"."utcStartDateTime" {order}, "Pin"."id" {order},
      "Pin"."Media.id" {order}, "Pin"."Merchant.id" {order}
