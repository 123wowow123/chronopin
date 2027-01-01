-- Optional sidebar data for one public company or person ($3). Never project comment
-- text, account details or the raw provider payloads.
WITH RECURSIVE parents AS (
    SELECT p.id, p.name, p."logoUrl" AS logo, p."parentCompanyId", ARRAY[c.id, p.id] AS path
    FROM "Company" c JOIN "Company" p ON p.id = c."parentCompanyId"
    WHERE NOT $3::boolean AND c.id = $1 AND p.id <> c.id
      AND NOT EXISTS (SELECT FROM "CompanyBlock" WHERE "userId"=$2 AND "companyId"=p.id)
    UNION ALL
    SELECT p.id, p.name, p."logoUrl", p."parentCompanyId", a.path || p.id
    FROM parents a JOIN "Company" p ON p.id = a."parentCompanyId"
    WHERE cardinality(a.path) <= 5 AND NOT p.id = ANY(a.path)
      AND NOT EXISTS (SELECT FROM "CompanyBlock" WHERE "userId"=$2 AND "companyId"=p.id)
), visible AS MATERIALIZED (
    SELECT p.id, p.title, p."utcStartDateTime" AS event_time
    FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL
      AND (CASE WHEN $3 THEN EXISTS(SELECT FROM "PinPerson" l WHERE l."pinId"=p.id AND l."personId"=$1)
                ELSE p."companyId"=$1 END)
      AND NOT EXISTS (SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($2,p."userId"),(p."userId",$2)))
), pins AS (
    SELECT p.id, left(p.title,180) AS title, extract(epoch FROM p.event_time)::bigint AS at,
           s.sentiment AS score, s.product, image."thumbName", image."originalUrl", pic."pictureUrl"
    FROM visible p JOIN "PinSentiment" s ON s."pinId"=p.id
    LEFT JOIN "ProductPicture" pic ON NOT $3 AND pic."companyId"=$1 AND pic.product=s.product
    LEFT JOIN LATERAL (
        SELECT m."thumbName", CASE WHEN m.type IN ('1','image') THEN m."originalUrl" END AS "originalUrl"
        FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
        WHERE NOT $3 AND pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL AND s.product IS NOT NULL
        ORDER BY m.type='1' DESC,pm.weight DESC,pm.id LIMIT 1
    ) image ON true
    WHERE s.sentiment IS NOT NULL
    ORDER BY p.event_time DESC,p.id DESC LIMIT 800
), comments AS (
    SELECT c."pinId" AS id, c.sentiment AS score, extract(epoch FROM c."utcCreatedDateTime")::bigint AS at
    FROM visible p JOIN "Comment" c ON c."pinId"=p.id
    WHERE c."utcDeletedDateTime" IS NULL
      AND NOT EXISTS (SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($2,c."userId"),(c."userId",$2)))
      AND (SELECT count(*) FROM "CommentReport" WHERE "commentId"=c.id AND "utcDismissedDateTime" IS NULL)<10
    ORDER BY c."utcCreatedDateTime" DESC,c.id DESC LIMIT 200
), executives AS (
    SELECT "name","title","salary","totalCompensation","bonus","stockAwards","optionAwards",
        "incentivePay","pensionChange","otherCompensation","currency","fiscalYear","sourceUrl",
        "estimated","estimateNote","payHistory"
    FROM "CompanyExecutive" WHERE NOT $3 AND "companyId"=$1 ORDER BY "rank",id LIMIT 32
)
SELECT jsonb_build_object(
    'parents',(SELECT jsonb_agg(jsonb_build_object('name',name,'logo',logo) ORDER BY cardinality(path)) FROM parents),
    'pins',(SELECT jsonb_agg(p ORDER BY p.at,p.id) FROM pins p),
    'comments',(SELECT jsonb_agg(c ORDER BY c.at) FROM comments c WHERE score IS NOT NULL),
    'executives',(SELECT jsonb_agg(e) FROM executives e)
)
