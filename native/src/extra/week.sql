SELECT p."id", p."utcStartDateTime", p."allDay", count(*) OVER ()::integer AS "watched"
       FROM "Favorite" f JOIN "Pin" p ON p."id" = f."pinId"
       WHERE f."userId" = $1 AND f."utcDeletedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL
         AND CASE WHEN p."allDay"
           THEN (p."utcStartDateTime" AT TIME ZONE 'UTC')::date - (now() AT TIME ZONE $2)::date BETWEEN 0 AND 6
           ELSE p."utcStartDateTime" >= now() AND p."utcStartDateTime" < now() + interval '7 days' END
       ORDER BY p."utcStartDateTime", p."id" LIMIT 100
