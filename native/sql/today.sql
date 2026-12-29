INSERT INTO "Notification" ("userId", "actorId", "type", "pinId", "pinDay")
        SELECT f."userId", p."userId", 'today', p."id", (now() AT TIME ZONE $2)::date
        FROM "Favorite" f
        JOIN "Pin" p ON p."id" = f."pinId" AND p."utcDeletedDateTime" IS NULL
        WHERE f."userId" = $1 AND f."utcDeletedDateTime" IS NULL
          AND (p."utcStartDateTime" AT TIME ZONE CASE WHEN p."allDay" THEN 'UTC' ELSE $2 END)::date
            = (now() AT TIME ZONE $2)::date
        ON CONFLICT ("userId", "pinId", "pinDay") WHERE "type" = 'today'
        DO UPDATE SET "utcDeletedDateTime" = NULL
        WHERE "Notification"."utcDeletedDateTime" IS NOT NULL
        RETURNING "userId"
