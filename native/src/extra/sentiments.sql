SELECT "Pin"."id", "Pin"."title", "Pin"."description", "PinSentiment"."textHash"
    FROM "Pin"
      JOIN "Company" ON "Company"."id" = "Pin"."companyId"
      LEFT JOIN "PinSentiment" ON "PinSentiment"."pinId" = "Pin"."id"
    WHERE "Pin"."utcDeletedDateTime" IS NULL
    ORDER BY "Pin"."id"
