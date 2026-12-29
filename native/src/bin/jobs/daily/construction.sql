SELECT p."id" AS "pinId", p."title", p."sourceUrl", f."profile"->'milestones' AS "milestones", COALESCE(jsonb_array_length(c."reviews"), 0) AS "reviews"
     FROM "Pin" p JOIN "PinFactory" f ON f."pinId" = p."id" LEFT JOIN "PinCriticReview" c ON c."pinId" = p."id"
     WHERE p."utcDeletedDateTime" IS NULL AND NOT (p."id" = ANY($1::int[])) AND COALESCE(c."source", '') <> 'hand'
       AND COALESCE(jsonb_array_length(c."reviews"), 0) < 3
       AND EXISTS (SELECT 1 FROM "PinTag" t WHERE t."pinId" = p."id" AND t."name" IN ('In Progress', 'Completed'))
