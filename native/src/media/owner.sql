SELECT 1 FROM "PinSentiment" JOIN "Pin" ON "Pin"."id" = "PinSentiment"."pinId"
       WHERE "Pin"."userId" = $1 AND "Pin"."companyId" = $2 AND "PinSentiment"."product" = $3::text::citext AND "Pin"."utcDeletedDateTime" IS NULL
       LIMIT 1
