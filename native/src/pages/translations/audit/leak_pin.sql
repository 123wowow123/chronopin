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
    (SELECT count(*) FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND (
      ((p."longFormSummary" ILIKE '%gemini%' OR p."longFormSummary" LIKE '%जेमिनी%')
        AND EXISTS (SELECT 1 FROM leak_patterns lp WHERE p."longFormSummary" ILIKE lp.pat)) OR ((p.description ILIKE '%gemini%' OR p.description LIKE '%जेमिनी%')
        AND EXISTS (SELECT 1 FROM leak_patterns lp WHERE p.description ILIKE lp.pat))
      OR EXISTS (SELECT 1 FROM "PinProTip" t WHERE t."pinId" = p.id AND ((t.tip ILIKE '%gemini%' OR t.tip LIKE '%जेमिनी%')
        AND EXISTS (SELECT 1 FROM leak_patterns lp WHERE t.tip ILIKE lp.pat)))
    )) AS pins_with_content_tracking
) q;
