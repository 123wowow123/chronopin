-- A picture of a competing product that has no pin of its own to borrow one
-- from (PinCompetitor, 0211). Keyed by the product's name, not the row: a
-- pin's list is replaced whole on every save, and many pins name the same
-- rival, which then shows the same picture.
--
--   key        the rival's name, trimmed and lower-cased.
--   name       the name as first saved.
--   imageUrl   our 320x216 copy in Azure Blob Storage.
--   sourceUrl  the picture it was made from.
--   pageUrl    the page it was found on, which credits it.
CREATE TABLE "CompetitorPicture" (
  "key"       varchar(200) PRIMARY KEY,
  "name"      varchar(200) NOT NULL,
  "imageUrl"  varchar(2000) NOT NULL,
  "sourceUrl" varchar(4000),
  "pageUrl"   varchar(4000) NOT NULL,
  "utcCreatedDateTime" timestamptz NOT NULL DEFAULT now()
);
