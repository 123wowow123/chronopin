SELECT "p"."id" FROM "Pin" AS "p"
    WHERE "p"."utcDeletedDateTime" IS NULL AND (
      "p"."utcStartDateTime" BETWEEN now() - interval '1 day' AND now() + interval '30 days'
      OR "p"."id" IN (SELECT "pinId" FROM "PinView" WHERE "day" > current_date - 7)
    )
    ORDER BY COALESCE("p"."utcUpdatedDateTime", "p"."utcCreatedDateTime"), "p"."id"
    LIMIT $1
