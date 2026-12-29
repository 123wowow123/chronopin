WITH leak_patterns AS (
  SELECT unnest(ARRAY[
    '%Translations completed using Gemini%',
    '%Traducciones completadas usando Gemini%',
    '%Traductions réalisées avec Gemini%',
    '%Übersetzungen wurden mit Gemini%',
    '%翻訳は Gemini%',
    '%使用 Gemini%完成翻译%',
    '%Gemini%를 사용하여 번역이%',
    '%जेमिनी%का उपयोग करके अनुवाद%',
    '%اكتملت الترجمات باستخدام Gemini%',
    '%การแปลเสร็จสมบูรณ์โดยใช้ Gemini%',
    '%Traduzioni completate utilizzando Gemini%',
    '%Переводы выполнены с использованием Gemini%',
    '%Traduções concluídas usando Gemini%',
    '%Terjemahan selesai menggunakan Gemini%',
    '%Bản dịch được hoàn thành bằng cách sử dụng Gemini%',
    '%Terjemahan diselesaikan menggunakan Gemini%'
  ]) AS pat
)
SELECT row_to_json(q)::text FROM (SELECT
    (SELECT count(*) FROM "PinTranslation" pt JOIN "Pin" p ON p.id = pt."pinId" WHERE p."utcDeletedDateTime" IS NULL
      AND (((pt."longFormSummary" ILIKE '%gemini%' OR pt."longFormSummary" LIKE '%जेमिनी%')
        AND EXISTS (SELECT 1 FROM leak_patterns lp WHERE pt."longFormSummary" ILIKE lp.pat)) OR ((pt.description ILIKE '%gemini%' OR pt.description LIKE '%जेमिनी%')
        AND EXISTS (SELECT 1 FROM leak_patterns lp WHERE pt.description ILIKE lp.pat))))
    + (SELECT count(*) FROM "PinProTipTranslation" ptt JOIN "PinProTip" t ON t.id = ptt."proTipId" JOIN "Pin" p ON p.id = t."pinId"
      WHERE p."utcDeletedDateTime" IS NULL AND ((ptt.tip ILIKE '%gemini%' OR ptt.tip LIKE '%जेमिनी%')
        AND EXISTS (SELECT 1 FROM leak_patterns lp WHERE ptt.tip ILIKE lp.pat))) AS translations_with_content_tracking
) q;
