-- Lock each ticker's initial weekly forecast percentage and creation timestamp
-- once created for the week. Later runs for the same (symbol, weekOf) record
-- their updated percentage in "latestPredictedPct" (shown on hover) and update
-- "utcGeneratedDateTime" and "reason", leaving "predictedPct" and
-- "utcCreatedDateTime" untouched.
ALTER TABLE "StockWeekForecast"
  ADD COLUMN "utcCreatedDateTime" timestamptz,
  ADD COLUMN "latestPredictedPct" numeric(7,2) CONSTRAINT "CK_StockWeekForecast_latestPct" CHECK ("latestPredictedPct" BETWEEN -100 AND 500);

UPDATE "StockWeekForecast"
SET "utcCreatedDateTime" = "utcGeneratedDateTime"
WHERE "utcCreatedDateTime" IS NULL;

ALTER TABLE "StockWeekForecast"
  ALTER COLUMN "utcCreatedDateTime" SET NOT NULL,
  ALTER COLUMN "utcCreatedDateTime" SET DEFAULT now();
