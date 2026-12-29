SELECT row_to_json(r) FROM (SELECT "l"."id", "l"."pinId", "l"."kind", "l"."title", "l"."price", "l"."currency", "l"."status", "l"."photos"[1] AS "photo", "l"."video",
              "l"."userId" AS "sellerId", "f"."firstId", "l"."utcDeletedDateTime" IS NOT NULL AS "deleted",
              (SELECT json_build_object('stars', "r"."stars", 'tags', "r"."tags", 'body', "r"."body", 'role', "r"."role")
               FROM "ListingRating" AS "r" WHERE "r"."listingId" = "l"."id" AND "r"."raterId" = $2) AS "myRating"
       FROM (SELECT "listingId", MIN("id") AS "firstId" FROM "Message" WHERE "conversationId" = $1 AND "listingId" IS NOT NULL GROUP BY "listingId") AS "f"
         JOIN "Listing" AS "l" ON "l"."id" = "f"."listingId"
       WHERE "l"."userId" IN ($2, $3)
       ORDER BY "f"."firstId" DESC) r
