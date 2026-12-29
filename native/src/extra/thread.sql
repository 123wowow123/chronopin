WITH RECURSIVE
      "above" ("id", "parentId", "userId", "start", "subthread") AS (
          SELECT "id", "parentId", "userId", "utcStartDateTime", "subthread"
          FROM "Pin"
          WHERE "id" = $1 AND "utcDeletedDateTime" IS NULL
        UNION
          SELECT "Pin"."id", "Pin"."parentId", "Pin"."userId", "Pin"."utcStartDateTime", "Pin"."subthread"
          FROM "Pin"
            JOIN "above" ON "Pin"."id" = "above"."parentId"
          WHERE "Pin"."utcDeletedDateTime" IS NULL
      ),
      "tree" ("id", "parentId", "userId", "start", "subthread") AS (
          SELECT "id", "parentId", "userId", "start", "subthread" FROM "above"
        UNION
          SELECT "Pin"."id", "Pin"."parentId", "Pin"."userId", "Pin"."utcStartDateTime", "Pin"."subthread"
          FROM "Pin"
            JOIN "tree" ON "Pin"."parentId" = "tree"."id"
          WHERE "Pin"."utcDeletedDateTime" IS NULL
      )
    SELECT "id", "parentId", "start", "subthread" FROM "tree"
