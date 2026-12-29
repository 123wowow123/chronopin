SELECT "p"."id", "p"."productName", "p"."title", "p"."description", "c"."name"::text AS "company", "b"."blurb",
                extract(day FROM now() - "b"."updatedAt")::int AS "days",
                CASE WHEN "b"."ratingScore" IS NULL THEN NULL ELSE "b"."ratingScore" || '/' || "b"."ratingMax" || ' ' || "b"."ratingSource" END AS "rating"
         FROM "Pin" AS "p" LEFT JOIN "Company" AS "c" ON "c"."id" = "p"."companyId" LEFT JOIN "ProductBlurb" AS "b" ON "b"."pinId" = "p"."id"
         WHERE "p"."id" = ANY($1::integer[]) AND ("b"."pinId" IS NULL OR "b"."updatedAt" < now() - make_interval(days => $2::integer))
