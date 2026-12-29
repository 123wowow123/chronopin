SELECT to_jsonb(r) FROM (SELECT t."symbol", max(t."name") AS "name", count(DISTINCT p."id")::int AS "pins", avg(s."sentiment")::float AS "sentiment",
       (array_agg(jsonb_build_object('id', p."id", 'title', p."title", 'start', to_char(p."utcStartDateTime", 'YYYY-MM-DD'), 'sentiment', s."sentiment")
         ORDER BY p."utcStartDateTime" DESC))[1:6] AS "titles"
     FROM "PinTicker" t
     JOIN "Pin" p ON p."id" = t."pinId" AND p."utcDeletedDateTime" IS NULL
       AND p."utcStartDateTime" BETWEEN now() - interval '7 days' AND now() + interval '7 days'
     LEFT JOIN "PinSentiment" s ON s."pinId" = p."id"
     WHERE t."utcRemovedDateTime" IS NULL AND t."assetClass" = 'stocks'
     GROUP BY t."symbol" ORDER BY count(DISTINCT p."id") DESC, t."symbol" LIMIT 30) r
