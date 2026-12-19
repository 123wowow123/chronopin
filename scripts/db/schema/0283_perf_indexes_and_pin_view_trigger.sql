-- 1. Lightweight viewCount update trigger for PinBaseCache on PinView changes.
-- Previously, every unique daily page view fired pinBaseCacheTouch ->
-- pinBaseCacheRefresh, taking advisory locks across the pin's duplicateGroup,
-- deleting all Media x Merchant rows, and re-evaluating all 9 correlated
-- subqueries of PinBaseView just to add 1 to viewCount.
CREATE OR REPLACE FUNCTION "pinBaseCacheSyncViewCount"() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  ids integer[];
BEGIN
  IF TG_OP = 'INSERT' THEN
    SELECT array_agg(DISTINCT "pinId") INTO ids FROM new_rows WHERE "pinId" IS NOT NULL;
  ELSIF TG_OP = 'DELETE' THEN
    SELECT array_agg(DISTINCT "pinId") INTO ids FROM old_rows WHERE "pinId" IS NOT NULL;
  ELSE
    SELECT array_agg(DISTINCT p) INTO ids FROM (
      SELECT "pinId" AS p FROM new_rows
      UNION
      SELECT "pinId" AS p FROM old_rows
    ) s WHERE p IS NOT NULL;
  END IF;
  IF ids IS NOT NULL AND cardinality(ids) > 0 THEN
    UPDATE "PinBaseCache" AS c
    SET "viewCount" = COALESCE((SELECT COUNT(*)::integer FROM "PinView" AS v WHERE v."pinId" = c."id"), 0)
    WHERE c."id" = ANY(ids);
  END IF;
  RETURN NULL;
END $$;

DROP TRIGGER IF EXISTS "PinView_pinBaseCache_ins" ON "PinView";
DROP TRIGGER IF EXISTS "PinView_pinBaseCache_upd" ON "PinView";
DROP TRIGGER IF EXISTS "PinView_pinBaseCache_del" ON "PinView";

CREATE TRIGGER "PinView_pinBaseCache_ins"
  AFTER INSERT ON "PinView"
  REFERENCING NEW TABLE AS new_rows
  FOR EACH STATEMENT EXECUTE FUNCTION "pinBaseCacheSyncViewCount"();

CREATE TRIGGER "PinView_pinBaseCache_upd"
  AFTER UPDATE ON "PinView"
  REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows
  FOR EACH STATEMENT EXECUTE FUNCTION "pinBaseCacheSyncViewCount"();

CREATE TRIGGER "PinView_pinBaseCache_del"
  AFTER DELETE ON "PinView"
  REFERENCING OLD TABLE AS old_rows
  FOR EACH STATEMENT EXECUTE FUNCTION "pinBaseCacheSyncViewCount"();

-- 2. Partial functional B-tree index matching Pin.findBySourceUrl /
-- Pin.findBySourceUrls so duplicate-URL and restaurant backing-pin lookups
-- use an index seek instead of a full-table regex scan.
CREATE INDEX IF NOT EXISTS "IX_Pin_sourceUrl_key"
  ON "Pin" (regexp_replace(btrim("sourceUrl"), '^https?://', '', 'i'))
  WHERE "utcDeletedDateTime" IS NULL AND "sourceUrl" IS NOT NULL;
