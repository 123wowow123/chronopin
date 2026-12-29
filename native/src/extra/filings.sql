WITH e AS (
        SELECT t."personId", t."filingId" AS "tradeFiling", MAX(t."filedDate") AS "filedDate",
               MAX(t."filedDate")::timestamptz AS "utcCreatedDateTime",
               pe."name"::text AS "personName", pe."photoUrl" AS "personPhotoUrl"
        FROM "PersonTrade" t
        JOIN "Person" pe ON pe."id" = t."personId"
        WHERE ($2::boolean = false OR EXISTS (
          SELECT 1 FROM "PersonTradeWatch" w
          WHERE w."userId" = $1 AND w."personId" = t."personId" AND w."utcDeletedDateTime" IS NULL
        ))
        GROUP BY t."personId", t."filingId", pe."name", pe."photoUrl"
        ORDER BY MAX(t."filedDate") DESC, t."personId"
        LIMIT $3::int
      )
      SELECT (row_number() OVER ())::int AS "id", 'trade' AS "type", NULL::int AS "pinId", NULL::text AS "pinTitle",
             NULL::int AS "commentId", NULL::text AS "commentText", NULL::int AS "companyId",
             NULL::text AS "companyName", NULL::text AS "companyLogoUrl", e."personName", e."personPhotoUrl", e."tradeFiling", e."personId", NULL::jsonb AS "move", NULL::jsonb AS "ticker",
             NULL::int AS "searchAlertId", NULL::text AS "searchName", NULL::text AS "searchQuery",
             (SELECT MAX(t."filedDate")::text FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling") AS "tradeFiledDate",
               (SELECT COUNT(DISTINCT COALESCE(t."ticker", t."id"::text))::int FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling") AS "tradeCount",
               (SELECT array_agg(DISTINCT t."ticker") FILTER (WHERE t."ticker" IS NOT NULL)
                  FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling") AS "tradeTickers",
               (SELECT COUNT(DISTINCT COALESCE(t."ticker", t."id"::text))::int FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling" AND t."txType" = 'purchase') AS "tradeBuys",
               (SELECT COUNT(DISTINCT COALESCE(t."ticker", t."id"::text))::int FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling" AND t."txType" IN ('sale', 'partial')) AS "tradeSells",
               (SELECT array_agg(DISTINCT t."ticker") FILTER (WHERE t."ticker" IS NOT NULL)
                  FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling" AND t."txType" = 'purchase') AS "tradeBuyTickers",
               (SELECT array_agg(DISTINCT t."ticker") FILTER (WHERE t."ticker" IS NOT NULL)
                  FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling" AND t."txType" IN ('sale', 'partial')) AS "tradeSellTickers",
               (SELECT COALESCE(jsonb_object_agg(v."ticker", v."value"), '{}'::jsonb) FROM (SELECT t."ticker", SUM((COALESCE(t."amountLow", 0) + COALESCE(t."amountHigh", t."amountLow", 0)) / 2)::float8 AS "value"
                  FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling" AND t."ticker" IS NOT NULL AND t."txType" = 'purchase' GROUP BY t."ticker") v) AS "tradeBuyValues",
               (SELECT COALESCE(jsonb_object_agg(v."ticker", v."value"), '{}'::jsonb) FROM (SELECT t."ticker", SUM((COALESCE(t."amountLow", 0) + COALESCE(t."amountHigh", t."amountLow", 0)) / 2)::float8 AS "value"
                  FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling" AND t."ticker" IS NOT NULL AND t."txType" IN ('sale', 'partial') GROUP BY t."ticker") v) AS "tradeSellValues",
               (SELECT array_agg(DISTINCT t."asset") FILTER (WHERE t."asset" IS NOT NULL)
                  FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling" AND t."ticker" IS NULL AND t."txType" = 'purchase') AS "tradeBuyAssets",
               (SELECT SUM((COALESCE(t."amountLow", 0) + COALESCE(t."amountHigh", t."amountLow", 0)) / 2)::float8
                  FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling" AND t."ticker" IS NULL AND t."txType" = 'purchase') AS "tradeBuyOtherValue",
               (SELECT array_agg(DISTINCT t."asset") FILTER (WHERE t."asset" IS NOT NULL)
                  FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling" AND t."ticker" IS NULL AND t."txType" IN ('sale', 'partial')) AS "tradeSellAssets",
               (SELECT SUM((COALESCE(t."amountLow", 0) + COALESCE(t."amountHigh", t."amountLow", 0)) / 2)::float8
                  FROM "PersonTrade" t WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling" AND t."ticker" IS NULL AND t."txType" IN ('sale', 'partial')) AS "tradeSellOtherValue",
               (SELECT jsonb_agg(DISTINCT jsonb_build_object('ticker', t."ticker", 'committee', c ->> 'committee', 'sector', c ->> 'sector'))
                  FROM "PersonTrade" t CROSS JOIN LATERAL jsonb_array_elements(COALESCE((SELECT jsonb_agg(DISTINCT jsonb_build_object('committee', pc."name", 'sector', x."sector", 'strong', cardinality(pc."sectors") <= 2))
  FROM (SELECT COALESCE((SELECT ts."sector" FROM "TickerSector" ts WHERE ts."ticker" = t."ticker"), t."sector") AS "sector") x
  JOIN "PersonCommittee" pc ON x."sector" = ANY (pc."sectors")
  WHERE pc."personId" = t."personId"), '[]'::jsonb)) c
                  WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling") AS "tradeConflicts",
             (SELECT COALESCE(jsonb_object_agg(v."ticker", v."assetType"), '{}'::jsonb)
                FROM (SELECT DISTINCT ON (t."ticker") t."ticker", t."assetType"
                      FROM "PersonTrade" t
                      WHERE t."personId" = e."personId" AND t."filingId" = e."tradeFiling"
                        AND t."ticker" IS NOT NULL AND t."assetType" IS NOT NULL AND t."assetType" <> 'ST'
                      ORDER BY t."ticker", t."id") v) AS "tradeTickerTypes",
             EXISTS (SELECT 1 FROM "PersonTradeWatch" w WHERE w."userId" = $1 AND w."personId" = e."personId" AND w."utcDeletedDateTime" IS NULL) AS "watched",
             e."utcCreatedDateTime", true AS "read",
             json_build_object('id', 0, 'userName', '', 'firstName', NULL, 'lastName', NULL, 'pictureUrl', NULL) AS "actor",
             false AS "followingBack", 1 AS "groupCount", e."filedDate"::text AS "groupDay",
             '{}'::int[] AS "pinIds", '{}'::timestamptz[] AS "pinStarts", '{}'::text[] AS "pinTitles"
      FROM e
      ORDER BY e."filedDate" DESC, e."personId"
