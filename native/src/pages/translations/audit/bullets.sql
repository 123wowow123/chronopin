SELECT row_to_json(q)::text FROM (SELECT
    (SELECT count(*) FROM (SELECT DISTINCT b."pinId", b.locale FROM (
  SELECT pt."pinId", pt.locale,
         regexp_replace(e.li, '<[^>]*>', '', 'g') AS en_li,
         regexp_replace(t.li, '<[^>]*>', '', 'g') AS tr_li
  FROM "PinTranslation" pt
  JOIN "Pin" p ON p.id = pt."pinId" AND p."utcDeletedDateTime" IS NULL
  CROSS JOIN LATERAL regexp_split_to_table(coalesce(p."longFormSummary", ''), '</li>') WITH ORDINALITY AS e(li, n)
  JOIN LATERAL (SELECT li, n FROM regexp_split_to_table(coalesce(pt."longFormSummary", ''), '</li>') WITH ORDINALITY AS x(li, n)) t ON t.n = e.n
  WHERE p."longFormSummary" ~ '<li>' AND ($1::integer IS NULL OR pt."utcUpdatedDateTime" >= now() - make_interval(days=>$1))
) b WHERE length(en_li) >= 60 AND en_li = tr_li AND en_li !~ '[^\x00-\x7F]' AND en_li ~* '\m(the|and|of|to|is|in|for|on|with|by|that|was|are|from|has|have|not|this|be|it)\M') x) AS identical_english_bullet_rows
) q;
