-- The week's top bullish and top bearish stock on the Notable trades page,
-- projected by the news job (stockOutlook task, 06:00 and 18:00) from the
-- pins and updates it has scraped, the high-volume days and the disclosed
-- trades. One row per side: each run replaces the pick, so the page always
-- shows the newest reading. `evidence` lists the pins the reasoning rests on
-- ([{pinId, title}]); `rationale` is our own words, never an author's text.
-- A projection from public news, not investment advice or a price target.
CREATE TABLE "StockOutlook" (
  "side"                 varchar(7) PRIMARY KEY CONSTRAINT "CK_StockOutlook_side" CHECK ("side" IN ('bullish', 'bearish')),
  "symbol"               varchar(16) NOT NULL,
  "name"                 varchar(255),
  "weekOf"               date NOT NULL,
  "rationale"            text NOT NULL,
  "evidence"             jsonb NOT NULL DEFAULT '[]'::jsonb,
  "utcGeneratedDateTime" timestamptz NOT NULL DEFAULT now()
);
