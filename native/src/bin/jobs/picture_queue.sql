WITH "lines" AS (
      SELECT "Pin"."companyId", lower("PinSentiment"."product"::text) AS "key",
             mode() WITHIN GROUP (ORDER BY "PinSentiment"."product"::text) AS "product",
             bool_or(EXISTS (
               SELECT 1 FROM "PinMedium" AS "pm" JOIN "Medium" AS "m" ON "m"."id" = "pm"."mediumId"
               WHERE "pm"."pinId" = "Pin"."id" AND "pm"."utcDeletedDateTime" IS NULL
                 AND ("m"."thumbName" IS NOT NULL OR ("m"."type" = '1' AND "m"."originalUrl" IS NOT NULL))
             )) AS "pictured"
      FROM "PinSentiment"
        JOIN "Pin" ON "Pin"."id" = "PinSentiment"."pinId"
      WHERE "Pin"."utcDeletedDateTime" IS NULL AND "Pin"."companyId" IS NOT NULL AND "PinSentiment"."product" IS NOT NULL
        AND ($1::integer IS NULL OR "Pin"."companyId" = $1)
      GROUP BY "Pin"."companyId", lower("PinSentiment"."product"::text)
    )
    SELECT "lines"."companyId", "Company"."name" AS "company", "lines"."product", "ProductPicture"."companyId" IS NOT NULL AS "checked"
    FROM "lines"
      JOIN "Company" ON "Company"."id" = "lines"."companyId"
      LEFT JOIN "ProductPicture" ON "ProductPicture"."companyId" = "lines"."companyId" AND lower("ProductPicture"."product"::text) = "lines"."key"
    WHERE NOT "lines"."pictured"
      AND ("ProductPicture"."companyId" IS NULL OR ($2 AND "ProductPicture"."pictureUrl" IS NULL))
    ORDER BY "checked", "Company"."name", "lines"."product"
