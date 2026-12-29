-- Dates asserted by a source remain recoverable when newer evidence wins.
-- A timed event retains wall-clock time in the author's chosen zone.
WITH source AS (
 SELECT id, "allDay" AS whole, "utcCreatedDateTime" AS posted,
   CASE WHEN "allDay" THEN 'UTC' ELSE $2::text END AS zone,
   coalesce("sourceStartDateTime","utcStartDateTime") AS s,
   CASE WHEN "sourceStartDateTime" IS NOT NULL THEN "sourceEndDateTime" ELSE "utcEndDateTime" END AS e,
   CASE lower("dateConfidence") WHEN 'confirmed' THEN 90 WHEN 'scheduled' THEN 75
    WHEN 'estimated' THEN 50 WHEN 'delayed' THEN 40 WHEN 'cancelled' THEN 40 WHEN 'unknown' THEN 25 ELSE -1 END AS score
 FROM "Pin" WHERE id=$1
), claims AS (
 SELECT r.id, confidence, stamp, kind, day, confidence>=50 AND stamp > posted + interval '1 hour' AS later,
   CASE WHEN kind='end' AND e IS NULL THEN -1 ELSE score END AS bar
 FROM source JOIN "PinReference" r ON r."pinId"=source.id
 CROSS JOIN LATERAL (VALUES ('start',r."startDate"),('end',r."endDate")) AS c(kind,day)
 CROSS JOIN LATERAL (SELECT coalesce(r."publishedDate"::timestamptz,r."utcCreatedDateTime") AS stamp) AS m
 WHERE day IS NOT NULL
), winners AS (
 SELECT DISTINCT ON(kind) kind,day FROM claims WHERE later OR confidence>bar
 ORDER BY kind,later DESC,CASE WHEN later THEN stamp END DESC,confidence DESC,stamp DESC,id
), picked AS (
 SELECT source.*,
   coalesce((SELECT day + (s AT TIME ZONE zone)::time FROM winners WHERE kind='start') AT TIME ZONE zone,s) AS a,
   coalesce((SELECT day + (coalesce(e,s) AT TIME ZONE zone)::time +
      CASE WHEN whole THEN interval '1 day' ELSE interval '0' END FROM winners WHERE kind='end') AT TIME ZONE zone,e) AS b
 FROM source
), resolved AS (
 SELECT *,CASE WHEN b>a AND (NOT whole OR b>a+interval '1 day') THEN b END AS finish FROM picked
), chosen AS (
 SELECT *,a<>s OR finish IS DISTINCT FROM e AS changed FROM resolved
)
UPDATE "Pin" p SET "utcStartDateTime"=a,"utcEndDateTime"=finish,
 "sourceStartDateTime"=CASE WHEN changed THEN s END,"sourceEndDateTime"=CASE WHEN changed THEN e END,
 "utcUpdatedDateTime"=now()
FROM chosen WHERE p.id=chosen.id AND (changed OR p."sourceStartDateTime" IS NOT NULL)
