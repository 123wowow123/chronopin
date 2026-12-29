WITH "picked" ("id") AS MATERIALIZED (
      SELECT DISTINCT unnest(ARRAY(
      SELECT "p"."id"
      FROM "Pin" AS "p"
      WHERE ("p"."utcStartDateTime", "p"."id") {op} ($2::timestamptz, $3::integer)
        AND "p"."utcDeletedDateTime" IS NULL
        AND ($1::integer=0 OR (
            NOT EXISTS (SELECT FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN (($1,p."userId"),(p."userId",$1)))
            AND NOT EXISTS (SELECT FROM "CompanyBlock" b WHERE b."userId"=$1 AND b."companyId"=p."companyId")
        ))
        AND "p"."id" IN (SELECT "Favorites"."pinId" FROM "Favorite" AS "Favorites"
       WHERE "Favorites"."utcDeletedDateTime" IS NULL AND "Favorites"."userId" = $1
       UNION
       SELECT "p"."id" FROM "CompanyFollow" AS "cf"
         INNER JOIN "Pin" AS "p" ON "p"."companyId" = "cf"."companyId" AND "p"."utcDeletedDateTime" IS NULL
         INNER JOIN "PinTagView" AS "pt" ON "pt"."pinId" = "p"."id"
           AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))
       WHERE "cf"."utcDeletedDateTime" IS NULL AND "cf"."userId" = $1)
        AND ($4::timestamptz IS NULL OR ("p"."utcCreatedDateTime" >= $4 OR EXISTS (SELECT 1 FROM "PinUpdate" AS "pu" WHERE "pu"."pinId" = "p"."id" AND "pu"."utcCreatedDateTime" >= $4)))
        AND ($6::integer IS NULL OR COALESCE((SELECT "pcs"."score" FROM "PinConfidence" AS "pcs" WHERE "pcs"."pinId" = "p"."id"), $6) >= $6 OR EXISTS (SELECT 1 FROM "PinTagView" AS "pt" WHERE "pt"."pinId" = "p"."id" AND ("pt"."name" = 'Predicted'::citext OR ("p"."dateConfidence" = 'estimated' AND "pt"."name" = 'Prediction Market'::citext))))
        AND NOT EXISTS (SELECT 1 FROM "CompanyHub" AS "ch" WHERE "ch"."pinId" = "p"."id")
        AND ($7::text IS NULL OR ST_DWithin("p"."location", $7::text::geography, $8::double precision))
      ORDER BY "p"."utcStartDateTime" {order}, "p"."id" {order}
      LIMIT $5))
    ),
