SELECT "p"."id", "p"."title", "p"."sourceUrl", "p"."utcStartDateTime", to_char("p"."originalStartDate", 'YYYY-MM-DD') AS "originalStartDate", "p"."utcUpdatedDateTime",
       COALESCE((SELECT json_agg(json_build_object('url', "r"."url")) FROM "PinReference" AS "r" WHERE "r"."pinId" = "p"."id"), '[]'::json) AS "references"
     FROM "Pin" AS "p"
     WHERE "p"."utcDeletedDateTime" IS NULL AND "p"."dateConfidence" = 'estimated' AND NOT "p"."id" = ANY($1::int[])
       AND ("p"."sourceUrl" ~* '(kalshi\.com|polymarket\.(com|us))/'
         OR EXISTS (SELECT 1 FROM "PinReference" AS "r" WHERE "r"."pinId" = "p"."id" AND "r"."url" ~* '(kalshi\.com|polymarket\.(com|us))/'))
     ORDER BY ("p"."utcStartDateTime" < now()) DESC, "p"."utcUpdatedDateTime" ASC NULLS FIRST, "p"."id"
