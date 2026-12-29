WITH companies AS (
 SELECT c.id,c.name::text,c.description,c."wikiUrl",c."websiteUrl",nullif(upper(trim(c."tickerSymbol")),'') AS ticker,
 c."hqAddress",c."marketCap"::float8,p.name::text AS parent,p."wikiUrl" AS "parentWiki"
 FROM "Company" c LEFT JOIN "Company" p ON p.id=c."parentCompanyId" WHERE $1::int IS NULL OR c.id=$1
), sectors AS (
 SELECT c.*,s.sic,s."sicLabel",s.cik,coalesce(s.sector,$2::jsonb->>c.ticker,(SELECT sector FROM "PersonTrade" WHERE ticker=c.ticker AND sector IS NOT NULL LIMIT 1)) AS sector,
 CASE WHEN s.sector IS NOT NULL THEN 'sic' WHEN $2::jsonb ? c.ticker THEN 'manual' ELSE 'name' END AS how
 FROM companies c LEFT JOIN "TickerSector" s ON s.ticker=c.ticker
)
SELECT c.id,to_jsonb(c) || jsonb_build_object(
 'executives',(SELECT jsonb_agg(jsonb_build_object('name',e.name,'title',e.title) ORDER BY e.rank,e.id) FROM "CompanyExecutive" e WHERE e."companyId"=c.id),
 'trades',(SELECT jsonb_build_object('count',count(*),'people',count(DISTINCT t."personId"),'first',min(t."txDate"),'last',max(t."txDate")) FROM "PersonTrade" t WHERE t.ticker=c.ticker),
 'committees',(SELECT jsonb_agg(q ORDER BY q.name) FROM (
  SELECT DISTINCT coalesce(pc."parentId",pc."committeeId") AS id,split_part(pc.name,': ',1) AS name FROM "PersonCommittee" pc
  WHERE c.sector=ANY(pc.sectors) AND pc."personId" IN (SELECT "personId" FROM "PersonTrade" WHERE ticker=c.ticker)) q)
 ) FROM sectors c ORDER BY c.id
