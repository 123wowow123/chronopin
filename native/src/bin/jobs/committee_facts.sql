WITH groups AS (
 SELECT pc."committeeId" AS id,pc.name,pc.chamber,pc."parentId",pc.sectors,
 jsonb_agg(jsonb_build_object('name',p.name,'slug',p.slug,'title',pc.title) ORDER BY pc.rank NULLS LAST,p.name) AS members
 FROM "PersonCommittee" pc JOIN "Person" p ON p.id=pc."personId"
 GROUP BY pc."committeeId",pc.name,pc.chamber,pc."parentId",pc.sectors
), flags AS (
 SELECT pc."committeeId" AS id,t."personId",coalesce(t.ticker,left(t.asset,30)) AS asset
 FROM "PersonTrade" t JOIN "PersonCommittee" pc ON pc."personId"=t."personId"
 LEFT JOIN "TickerSector" ts ON ts.ticker=t.ticker
 WHERE coalesce(ts.sector,t.sector)=ANY(pc.sectors)
)
SELECT g.id,to_jsonb(g)||jsonb_build_object('parent',p.name,
 'subs',(SELECT jsonb_agg(jsonb_build_object('name',s.name,'id',s.id,'count',jsonb_array_length(s.members)) ORDER BY s.id) FROM groups s WHERE s."parentId"=g.id),
 'flagged',(SELECT jsonb_build_object('trades',count(*),'people',count(DISTINCT "personId")) FROM flags f WHERE f.id=g.id),
 'top',(SELECT jsonb_agg(a) FROM (SELECT asset,count(*) AS n FROM flags f WHERE f.id=g.id GROUP BY asset ORDER BY 2 DESC,1 LIMIT 6) a))
 FROM groups g LEFT JOIN groups p ON p.id=g."parentId" ORDER BY g.id
