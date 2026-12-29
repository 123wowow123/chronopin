SELECT t."pinId", p."title", p."sourceUrl", t."reviews", t."source" FROM "{table}" t JOIN "Pin" p ON p."id" = t."pinId"
       WHERE p."utcDeletedDateTime" IS NULL AND NOT (p."id" = ANY($1::int[])) AND t."source" <> 'hand'
       AND (jsonb_array_length(t."reviews") < $2 OR EXISTS (SELECT 1 FROM jsonb_array_elements(t."reviews") r WHERE r->>'publishedDate' IS NULL AND r->>'quote' IS NOT NULL AND r->>'url' NOT ILIKE '%guide.michelin.com%'))
       ORDER BY t."checkedAt" ASC, t."pinId" LIMIT $3
