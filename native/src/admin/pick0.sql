INSERT INTO "StockOutlook" ("side", "symbol", "name", "weekOf", "rationale", "evidence", "utcGeneratedDateTime")
         VALUES ($1, $2, $3, $4, $5, $6::jsonb, now())
         ON CONFLICT ("side") DO UPDATE SET "symbol" = EXCLUDED."symbol", "name" = EXCLUDED."name", "weekOf" = EXCLUDED."weekOf",
           "rationale" = EXCLUDED."rationale", "evidence" = EXCLUDED."evidence", "utcGeneratedDateTime" = now()
