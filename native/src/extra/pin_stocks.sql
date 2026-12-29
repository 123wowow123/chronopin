SELECT t.symbol,t.name,t."assetClass",t.origin,t.relation,t.note,
 (SELECT CASE WHEN s.price IS NULL THEN NULL ELSE json_build_object('price',s.price::float8,'at',s."utcPriceDateTime") END
  FROM "PinTickerPrice" s WHERE s."pinTickerId"=t.id AND s.kind='posted' ORDER BY s."utcSetDateTime" DESC,s.id DESC LIMIT 1) AS posted,
 ARRAY(SELECT json_build_object('utcStartDateTime',s."utcStartDateTime",'day',s.day,
 'price',CASE WHEN s.price IS NULL THEN NULL ELSE json_build_object('price',s.price::float8,'at',s."utcPriceDateTime") END,
 'current',s."utcStartDateTime"=p."utcStartDateTime")
 FROM "PinTickerPrice" s WHERE s."pinTickerId"=t.id AND s.kind='start'
 ORDER BY s."utcStartDateTime"=p."utcStartDateTime" DESC,s."utcSetDateTime" DESC,s.id DESC) AS starts
FROM "PinTicker" t JOIN "Pin" p ON t."pinId"=p.id AND p."utcDeletedDateTime" IS NULL
WHERE t."pinId"=$1 AND t."utcRemovedDateTime" IS NULL
ORDER BY CASE t.relation WHEN 'company' THEN 0 WHEN 'related' THEN 1 ELSE 2 END,t.id
