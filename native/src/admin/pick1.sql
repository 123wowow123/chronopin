INSERT INTO "StockOutlookHistory" ("side", "symbol", "name", "weekOf", "rationale", "evidence")
         VALUES ($1, $2, $3, $4, $5, $6::jsonb)
         ON CONFLICT ("weekOf", "side", "symbol") DO UPDATE SET "name" = EXCLUDED."name",
           "rationale" = EXCLUDED."rationale", "evidence" = EXCLUDED."evidence", "utcGeneratedDateTime" = now()
