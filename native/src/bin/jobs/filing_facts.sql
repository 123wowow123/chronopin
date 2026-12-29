WITH trades AS (
 SELECT t.id,t.chamber,t."filingId",p.name::text AS filer,p.slug,t."filedDate",t."sourceUrl",t."txDate",t.asset,t.ticker,t."txType",t."amountLow",t."amountHigh",t.owner,
 coalesce(ts.sector,t.sector) AS sector,ARRAY(SELECT DISTINCT split_part(pc.name,': ',1) FROM "PersonCommittee" pc WHERE pc."personId"=t."personId" AND coalesce(ts.sector,t.sector)=ANY(pc.sectors) ORDER BY 1) AS conflicts
 FROM "PersonTrade" t JOIN "Person" p ON p.id=t."personId" LEFT JOIN "TickerSector" ts ON ts.ticker=t.ticker
)
SELECT chamber||':'||"filingId",jsonb_agg(t ORDER BY "txDate",id)
 FROM trades t GROUP BY chamber,"filingId",filer ORDER BY chamber,"filingId",filer
