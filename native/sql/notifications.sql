SELECT row_to_json(r) FROM (WITH visible AS (
        SELECT n."id", n."type", n."pinId", p."title" AS "pinTitle",
               p."utcStartDateTime" AS "pinStart",
               n."commentId", c."text" AS "commentText",
               n."companyId", co."name"::text AS "companyName", co."logoUrl" AS "companyLogoUrl",
               pe."name"::text AS "personName", pe."photoUrl" AS "personPhotoUrl", n."tradeFiling", n."personId", n."move", n."ticker",
               n."searchAlertId", COALESCE(NULLIF(btrim(ss."label"), ''), ss."query") AS "searchName", ss."query" AS "searchQuery",
               n."utcCreatedDateTime", n."utcReadDateTime",
               to_char((n."utcCreatedDateTime" AT TIME ZONE $2)::date, 'YYYY-MM-DD') AS "groupDay",

        concat(
          CASE n."type"
            WHEN 'pin' THEN concat('pin:', n."actorId")
            WHEN 'company' THEN concat('company:', n."companyId")
            WHEN 'companyUpdate' THEN concat('companyUpdate:', n."companyId")
            WHEN 'search' THEN concat('search:', n."searchAlertId")
            WHEN 'today' THEN concat('watch:', n."userId", ':', n."pinId")
            WHEN 'soon' THEN concat('watch:', n."userId", ':', n."pinId")
            WHEN 'start' THEN concat('watch:', n."userId", ':', n."pinId")
            ELSE concat('one:', n."id")
          END,
          ':', (n."utcCreatedDateTime" AT TIME ZONE $2::text)::date
        ) AS "groupKey",
               json_build_object(
                 'id', a."id",
                 'userName', a."userName",
                 'firstName', a."firstName",
                 'lastName', a."lastName",
                 'pictureUrl', a."pictureUrl"
               ) AS "actor",
               EXISTS (SELECT 1 FROM "Follow" f
                 WHERE f."followerId" = n."userId" AND f."followeeId" = n."actorId"
                   AND f."utcDeletedDateTime" IS NULL) AS "followingBack"

      FROM "Notification" n
      JOIN "User" a ON a."id" = n."actorId" AND a."utcDeletedDateTime" IS NULL
      LEFT JOIN "Pin" p ON p."id" = n."pinId"
      LEFT JOIN "Comment" c ON c."id" = n."commentId"
      LEFT JOIN "Company" co ON co."id" = n."companyId"
      LEFT JOIN "Person" pe ON pe."id" = n."personId"
      LEFT JOIN "SearchAlert" ss ON ss."id" = n."searchAlertId"
      WHERE (n."pinId" IS NULL OR (p."id" IS NOT NULL AND p."utcDeletedDateTime" IS NULL))
        AND (n."commentId" IS NULL OR (c."id" IS NOT NULL AND c."utcDeletedDateTime" IS NULL))
        AND (n."companyId" IS NULL OR co."id" IS NOT NULL)
        AND (n."personId" IS NULL OR pe."id" IS NOT NULL)
        AND (n."searchAlertId" IS NULL OR (ss."id" IS NOT NULL AND ss."utcDeletedDateTime" IS NULL))
        AND NOT EXISTS (SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN ((n."userId",n."actorId"),(n."actorId",n."userId")))
        AND NOT EXISTS (SELECT 1 FROM "CompanyBlock" cb WHERE cb."userId" = n."userId" AND cb."companyId" = COALESCE(n."companyId", p."companyId"))
          AND n."userId" = $1 AND n."utcDeletedDateTime" IS NULL
          AND ($4::text IS NULL OR n."type"::text = $4
               OR ($4 = 'unread' AND n."utcReadDateTime" IS NULL)
               OR ($4 = 'watching' AND n."type" IN ('today','start','soon','update','thread','move','ticker','trade','company','companyUpdate','pin')))
      ),
      entries AS (
        -- The newest of each batch stands for it, and a batch counts as read
        -- only once every notification in it has been.
        SELECT DISTINCT ON ("groupKey") *,
               -- Alerts for one pin fold into one entry, not a batch of pins.
               (CASE WHEN "type" IN ('today', 'soon', 'start') THEN 1
                     ELSE COUNT(*) OVER (PARTITION BY "groupKey") END)::int AS "groupCount",
               bool_and("utcReadDateTime" IS NOT NULL) OVER (PARTITION BY "groupKey") AS "read",
               array_agg("pinId") FILTER (WHERE "pinId" IS NOT NULL)
                 OVER (PARTITION BY "groupKey" ORDER BY "utcCreatedDateTime" DESC, "id" DESC
                       ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING) AS "pinIds",
               -- Aggregated over the same window, so a pin and its start line up.
               array_agg("pinStart") FILTER (WHERE "pinId" IS NOT NULL)
                 OVER (PARTITION BY "groupKey" ORDER BY "utcCreatedDateTime" DESC, "id" DESC
                       ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING) AS "pinStarts",
               array_agg("pinTitle") FILTER (WHERE "pinId" IS NOT NULL)
                 OVER (PARTITION BY "groupKey" ORDER BY "utcCreatedDateTime" DESC, "id" DESC
                       ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING) AS "pinTitles"
        FROM visible
        ORDER BY "groupKey", "utcCreatedDateTime" DESC, "id" DESC
      ),
      -- Only the entries the list shows pay for the trade summaries below.
      page AS (
        SELECT * FROM entries
        ORDER BY "utcCreatedDateTime" DESC, "id" DESC
        LIMIT $3 OFFSET $5
      )
      SELECT e."id", e."type", e."pinId", e."pinTitle", e."commentId", e."commentText", e."companyId",
             e."companyName", e."companyLogoUrl", e."personName", e."personPhotoUrl", e."tradeFiling", e."move", e."ticker",
             e."searchAlertId", e."searchName", e."searchQuery",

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
             e."utcCreatedDateTime", e."read", e."actor",
             e."followingBack", e."groupCount", e."groupDay",
             COALESCE(e."pinIds"[1:100], '{}') AS "pinIds",
             COALESCE(e."pinStarts"[1:100], '{}') AS "pinStarts",
             COALESCE(e."pinTitles"[1:3], '{}') AS "pinTitles"
      FROM page e
      ORDER BY e."utcCreatedDateTime" DESC, e."id" DESC) r
