-- Google search interest in a stock ("<TICKER> stock") over the last few days,
-- hourly, 0-100 against those days' peak: the line in the Searches column on the
-- Notable trades page and in the week's outlook. Google throttles hard, so the
-- news job (stockOutlook task, 06:00 and 18:00) reads it once per stock and
-- the page serves the stored line; a page view that finds none reads Google
-- itself and stores the answer here too. `days` is the span the series covers.
CREATE TABLE "StockSearchInterest" (
  "symbol"          varchar(16) PRIMARY KEY,
  "days"            smallint NOT NULL,
  "series"          jsonb NOT NULL,
  "utcReadDateTime" timestamptz NOT NULL DEFAULT now()
);
