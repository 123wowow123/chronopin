SELECT COUNT(DISTINCT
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
        )) AS "count"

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
        AND n."userId" = $1 AND n."utcReadDateTime" IS NULL AND n."utcDeletedDateTime" IS NULL
