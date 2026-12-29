SELECT "p"."id", "p"."title", "p"."description", "p"."utcStartDateTime" AS "start", "p"."sourceUrl", "f"."checkedAt", count(*) OVER () AS "total"
     FROM "Pin" AS "p" LEFT JOIN "PinForecast" AS "f" ON "f"."pinId" = "p"."id"
     WHERE "p"."utcDeletedDateTime" IS NULL AND "p"."dateConfidence" = 'estimated' AND "p"."utcStartDateTime" > now() - interval '1 day'
       AND "p"."sourceUrl" ~* '(polymarket|kalshi)\.com'
       AND ("f"."pinId" IS NULL OR "f"."checkedAt" < now() - make_interval(days => $2))
       AND NOT ("p"."id" = ANY($3::integer[]))
     ORDER BY ("f"."pinId" IS NULL) DESC, "p"."utcStartDateTime", "p"."id" LIMIT $1
