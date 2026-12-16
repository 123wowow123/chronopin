-- A per-ticker forecast of a stock's move over one week (the Monday it starts),
-- saved by the news job (stockOutlook task) for the tickers on the Notable
-- trades high-volume panels. `predictedPct` is a percentage (2 = +2%); the page
-- sets it beside the move actually made so far that week, and shows `reason`
-- (our own words, from the pins and prices) when the number is hovered.
-- A projection from public news, not investment advice or a price target.
CREATE TABLE "StockWeekForecast" (
  "symbol"               varchar(16) NOT NULL,
  "weekOf"               date NOT NULL,
  "predictedPct"         numeric(7,2) NOT NULL CONSTRAINT "CK_StockWeekForecast_pct" CHECK ("predictedPct" BETWEEN -100 AND 500),
  "reason"               text NOT NULL,
  "utcGeneratedDateTime" timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY ("symbol", "weekOf")
);
