-- $1 viewer, $2 optional historical year, $3 locale. Keep this list in tab
-- order: only a pin actually shown on an earlier shelf is excluded later.
WITH RECURSIVE shelves AS (
  SELECT name, ord::int AS shelf
  FROM unnest(ARRAY['Electronics','Audio','Fashion','Watches','Gaming',
      'Tabletop','Collectibles','Ice Cream','Snack','Alcoholic Drinks','Comics']::citext[])
       WITH ORDINALITY AS s(name,ord)
), clock AS (
  SELECT extract(year FROM now() AT TIME ZONE 'UTC')::int AS current_year
), candidates AS MATERIALIZED (
  SELECT p.id, p."productName" AS name, p."utcStartDateTime" AS event_time,
    extract(year FROM p."utcStartDateTime" AT TIME ZONE 'UTC')::int AS year,
    s.shelf, b."pinId" IS NOT NULL AS curated,
    EXISTS (SELECT FROM "Merchant" m WHERE m."pinId"=p.id) AS listed
  FROM shelves s JOIN "PinTagView" t ON t.name=s.name AND t.kind<>'reserved'
  JOIN "Pin" p ON p.id=t."pinId"
  LEFT JOIN "ProductBlurb" b ON b."pinId"=p.id
  LEFT JOIN "PinConfidence" pc ON pc."pinId"=p.id
  WHERE p."utcDeletedDateTime" IS NULL AND {public}
    AND nullif(trim(p."productName"),'') IS NOT NULL
    AND coalesce(pc.score,100)>=coalesce(
      (SELECT CASE WHEN value->>'enabled'='false' THEN 0 ELSE (value->>'threshold')::int END
       FROM "AppSetting" WHERE key='timelineConfidence'),70)
    AND p."utcStartDateTime"<make_timestamptz((SELECT current_year FROM clock)+1,1,1,0,0,0,'UTC')
    AND NOT EXISTS (SELECT FROM "PinTagView" x WHERE x."pinId"=p.id
      AND x.name=ANY(ARRAY['Restaurant','Restaurant Opening','Top Restaurants','Movie','Festival','Conference']::citext[]))
), archive AS (
  SELECT year FROM candidates WHERE event_time<=now()
  GROUP BY year HAVING count(DISTINCT lower(name))>=8
  ORDER BY year DESC LIMIT 6
), editions AS (
  -- Always compute the default guide to find its actual newest shelf year.
  -- Only a request for a valid past year needs a second walk.
  SELECT NULL::int AS requested
  UNION ALL
  SELECT year FROM archive,clock WHERE year=$2::int AND year<current_year
), walk(requested,shelf,taken,chosen) AS (
  SELECT requested,0,ARRAY[]::int[],ARRAY[]::int[] FROM editions
  UNION ALL
  SELECT w.requested,w.shelf+1,w.taken||batch.ids,batch.ids
  FROM walk w CROSS JOIN clock
  CROSS JOIN LATERAL (
    WITH available AS MATERIALIZED (
      SELECT * FROM candidates
      WHERE shelf=w.shelf+1 AND id<>ALL(w.taken)
        AND year BETWEEN coalesce(w.requested,current_year-1) AND coalesce(w.requested,current_year)
    ), target AS (
      -- Each shelf rolls over when its first release arrives. An empty
      -- previous year also allows upcoming products from this year.
      SELECT coalesce(w.requested,CASE
        WHEN EXISTS (SELECT FROM available WHERE year=current_year AND event_time<=now())
          OR NOT EXISTS (SELECT FROM available WHERE year=current_year-1)
        THEN current_year ELSE current_year-1 END) AS year
    )
    SELECT ARRAY(
      SELECT id FROM (
        SELECT DISTINCT ON (lower(name)) id,curated,listed,event_time
        FROM available JOIN target USING(year)
        ORDER BY lower(name),curated DESC,listed DESC,event_time DESC,id DESC
      ) products
      ORDER BY curated DESC,listed DESC,event_time DESC,id DESC LIMIT 12
    ) AS ids
  ) batch
  WHERE w.shelf<(SELECT count(*) FROM shelves)
), ranked AS MATERIALIZED (
  SELECT w.requested,c.id,c.name,c.shelf,c.year,c.event_time,pick.rank
  FROM walk w CROSS JOIN LATERAL unnest(w.chosen) WITH ORDINALITY AS pick(id,rank)
  JOIN candidates c ON c.id=pick.id AND c.shelf=w.shelf
), latest AS (
  SELECT coalesce(max(year),(SELECT current_year FROM clock)) AS year
  FROM ranked WHERE requested IS NULL
), past AS (
  SELECT a.year FROM archive a,latest WHERE a.year<latest.year ORDER BY a.year DESC LIMIT 5
), selected AS (
  SELECT (SELECT year FROM past WHERE year=$2) AS requested
), cards AS (
  SELECT r.id,r.name,r.shelf,r.rank,p.title,c.name AS company,m.media,
    coalesce(nullif(tr.blurb,''),nullif(b.blurb,''),
      nullif(left(trim(regexp_replace(p.description,'<[^>]*>|&nbsp;|\s+',' ','gi')),180),''),p.title) AS blurb,
    coalesce(review.score,b."ratingScore") AS "ratingScore",
    coalesce(review.maximum,b."ratingMax") AS "ratingMax",
    coalesce(review.source,b."ratingSource") AS "ratingSource",
    CASE WHEN review.score IS NOT NULL THEN review.url
         WHEN b."ratingUrl" LIKE 'https://%' THEN b."ratingUrl" END AS "ratingUrl",
    EXISTS (SELECT FROM "Like" l WHERE l."userId"=$1 AND l."pinId"=r.id
      AND l."utcDeletedDateTime" IS NULL) AS liked,
    (r.event_time AT TIME ZONE 'UTC')::date AS "releaseDate",r.event_time>now() AS upcoming,
    (r.shelf<>10 AND NOT safety.adult
      AND safety.details !~* '\m(not for (kids|children)|unsuitable for (kids|children)|adults only|18\+|rated r|mature audience)'
      AND (safety.family OR safety.details ~* '\m((kids?|child(ren)?|family)[- ]friendly|for (kids|children|toddlers|babies))\M')
    ) AS "kidsFriendly"
  FROM ranked r JOIN "Pin" p ON p.id=r.id
  LEFT JOIN "Company" c ON c.id=p."companyId"
  LEFT JOIN "ProductBlurb" b ON b."pinId"=r.id
  LEFT JOIN "ProductBlurbTranslation" tr ON tr."pinId"=r.id AND tr.locale=$3
  -- A single review keeps its scale and source. Multiple sources share
  -- a normalized percentage, with no one source's URL attributed to it.
  CROSS JOIN LATERAL (
    SELECT CASE WHEN count(*)>1 THEN round(avg(rt.score*100/rt."scoreMax"))
                ELSE max(rt.score) END AS score,
      CASE WHEN count(*)>1 THEN 100 ELSE max(rt."scoreMax") END AS maximum,
      CASE WHEN count(*)>1 THEN count(*)||' reviews' ELSE max(rt.source) END AS source,
      CASE WHEN count(*)=1 AND max(rt.url) LIKE 'https://%' THEN max(rt.url) END AS url
    FROM "PinRating" rt WHERE rt."pinId"=r.id AND rt."scoreMax">0 AND rt.source NOT ILIKE '%forecast'
  ) review
  CROSS JOIN LATERAL (
    SELECT bool_or(t.name::text ~* '^(alcohol(ic drinks)?|cider|beer|wine|whisky|whiskey|bourbon|vodka|gin|cocktails?|sake)$') AS adult,
      bool_or(t.name::text ~* '^(kids?|family|child(ren)?|toys?|toddlers?|babies|baby)([- ]friendly)?$') AS family,
      concat_ws(' ',p.title,r.name,b.blurb,p.description) AS details
    FROM "PinTagView" t WHERE t."pinId"=r.id
  ) safety
  LEFT JOIN LATERAL (
    SELECT json_agg(media) AS media FROM (
      SELECT m."thumbName",m."originalUrl",m.type,m."authorName"
      FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
      WHERE pm."pinId"=r.id AND pm."utcDeletedDateTime" IS NULL AND coalesce(pm.weight,1)>=1
        AND (m."thumbName" IS NOT NULL OR m.type IN ('1','3'))
      ORDER BY m.type='1' DESC,pm.weight DESC,pm.id LIMIT 10
    ) media
  ) m ON true
  WHERE r.requested IS NOT DISTINCT FROM (SELECT requested FROM selected)
)
SELECT jsonb_build_object(
  'years',ARRAY[latest.year]||ARRAY(SELECT year FROM past ORDER BY year DESC),
  'year',coalesce(selected.requested,latest.year),
  'cards',coalesce((SELECT jsonb_agg(c ORDER BY shelf,rank) FROM cards c),'[]'::jsonb))
FROM latest,selected
