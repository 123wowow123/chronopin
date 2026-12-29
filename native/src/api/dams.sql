SELECT p.id, p.title, d."state", d."scope", d."heightFt", d."storageAcreFt"::float8 AS "storageAcreFt", d."addedStorageAcreFt"::float8 AS "addedStorageAcreFt",
            d."capacityMw"::float8 AS "capacityMw", p.price::float8 AS price, p."priceCurrency",
            (SELECT t.name::text FROM "PinTag" t WHERE t."pinId" = p.id AND t.name IN ('Proposed', 'In Progress', 'Completed', 'Withdrawn') LIMIT 1) AS status,
            ST_Y(p.location::geometry) AS lat, ST_X(p.location::geometry) AS lon,
            p."utcStartDateTime"::text AS start, p."utcEndDateTime"::text AS "end"
     FROM "PinDam" d JOIN "Pin" p ON p.id = d."pinId"
     WHERE p."utcDeletedDateTime" IS NULL
     ORDER BY p."utcStartDateTime", p.id
