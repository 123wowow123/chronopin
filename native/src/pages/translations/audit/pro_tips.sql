WITH pro_tip_items AS (
  SELECT t.id AS "proTipId",
         t."pinId",
         (SELECT count(*) FROM "PinProTipTranslation" ptt
          WHERE ptt."proTipId" = t.id
            AND btrim(ptt."sourceHash") = encode(digest(t.tip, 'sha1'), 'hex')
            AND length(btrim(ptt.tip)) > 0
            AND length(ptt.tip) <= 1500
            AND NOT (length(t.tip) > 40 AND ptt.tip = t.tip AND t.tip ~* '\m(the|and|of|to|is|in|for|on|with|by|that|was|are|from|has|have|not|this|be|it)\M')
            AND NOT (ptt.locale IN ('ja','zh','ko','ru','ar','hi','th') AND length(t.tip) > 40 AND t.tip ~* '\m(the|and|of|to|is|in|for|on|with|by|that|was|are|from|has|have|not|this|be|it)\M' AND ptt.tip !~ '[^\x00-\x7F]')
            AND NOT (ptt.locale = 'th' AND (ptt.tip ~ 'พ\.ศ\.' OR (ptt.tip ~ '(^|[^0-9])(25[5-8][0-9])([^0-9]|$)' AND replace(t.tip, ',', '') !~ '(^|[^0-9])(25[5-8][0-9])([^0-9]|$)')))
            AND NOT (ptt.tip ~ '&(amp|lt|gt|quot|apos|nbsp|#[0-9]+|#x[0-9a-fA-F]+|ldquo|rdquo|laquo|raquo|ndash|atilde);')
            AND NOT (ptt.tip ~ '[⟦⟧]')
         ) AS locales_done
  FROM "PinProTip" t
  JOIN "Pin" p ON p.id = t."pinId" AND p."utcDeletedDateTime" IS NULL
),
pro_tip_counts AS (
  SELECT
    count(*) AS total_pro_tips,
    count(*) FILTER (WHERE locales_done = 15) AS pro_tips_complete,
    count(*) FILTER (WHERE locales_done < 15) AS pro_tips_incomplete,
    count(DISTINCT "pinId") FILTER (WHERE locales_done < 15) AS pins_with_incomplete_pro_tips
  FROM pro_tip_items
)
SELECT row_to_json(pro_tip_counts)::text FROM pro_tip_counts;
