WITH "candidate" AS (
        SELECT "p"."id", "p"."productName", "p"."utcStartDateTime",
          EXISTS (SELECT 1 FROM "Merchant" AS "m" WHERE "m"."pinId" = "p"."id") AS "listed",
          EXISTS (SELECT 1 FROM "ProductBlurb" AS "b" WHERE "b"."pinId" = "p"."id") AS "blurbed"
        FROM "Pin" AS "p"
        WHERE "p"."utcDeletedDateTime" IS NULL
          AND ($2::integer IS NULL OR COALESCE((SELECT "score" FROM "PinConfidence" WHERE "pinId"=p.id), $2) >= $2)
          AND nullif("p"."productName", '') IS NOT NULL
          AND "p"."utcStartDateTime" >= COALESCE(make_timestamptz($6::integer, 1, 1, 0, 0, 0, 'UTC'), date_trunc('year', now()) - interval '1 year')
          AND "p"."utcStartDateTime" < COALESCE(make_timestamptz($6::integer + 1, 1, 1, 0, 0, 0, 'UTC'), date_trunc('year', now()) + interval '1 year')
          AND EXISTS (SELECT 1 FROM "PinTagView" AS "c" WHERE "c"."pinId" = "p"."id" AND "c"."kind" <> 'reserved' AND "c"."name" = $1::text::citext)
          AND NOT EXISTS (SELECT 1 FROM "PinTagView" AS "x" WHERE "x"."pinId" = "p"."id" AND "x"."name" = ANY($4::text[]::citext[]))
          AND "p"."id" <> ALL($5::integer[])
      ), "shown" AS (
        SELECT CASE
          WHEN $6::integer IS NOT NULL THEN make_timestamptz($6::integer, 1, 1, 0, 0, 0, 'UTC')
          WHEN EXISTS (SELECT 1 FROM "candidate" WHERE "utcStartDateTime" >= date_trunc('year', now()) AND "utcStartDateTime" <= now())
            OR NOT EXISTS (SELECT 1 FROM "candidate" WHERE "utcStartDateTime" < date_trunc('year', now()))
          THEN date_trunc('year', now())
          ELSE date_trunc('year', now()) - interval '1 year'
        END AS "from"
      )
      SELECT "id" FROM (
        SELECT DISTINCT ON (lower("productName")) "id", "utcStartDateTime", "listed", "blurbed"
        FROM "candidate", "shown"
        WHERE "utcStartDateTime" >= "shown"."from" AND "utcStartDateTime" < "shown"."from" + interval '1 year'
        ORDER BY lower("productName"), "blurbed" DESC, "listed" DESC, "utcStartDateTime" DESC, "id" DESC
      ) AS "one"
      ORDER BY "blurbed" DESC, "listed" DESC, "utcStartDateTime" DESC, "id" DESC
      LIMIT $3::int
