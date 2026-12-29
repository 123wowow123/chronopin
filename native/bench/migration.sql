-- For an empty, disposable PostGIS database after jobs create:db.
-- Run with psql -X -v ON_ERROR_STOP=1 and autocommit, without --single-transaction.
-- PinBaseCache and PinTagCache each hold a lock per pin until commit.
SET TIME ZONE 'UTC';

DO $seed$
BEGIN
    IF EXISTS (SELECT FROM "Pin") OR EXISTS (SELECT FROM "PinBaseCache") THEN
        RAISE EXCEPTION 'Migration benchmark requires a fresh database';
    END IF;

    INSERT INTO "User" (id, "userName", "firstName", "lastName", email, "utcCreatedDateTime")
    VALUES (80001, '@publisher', 'Fixture', 'Publisher', 'publisher@example.invalid', '2026-11-01 00:00:00+00');

    FOR first_id IN 1..24000 BY 1000 LOOP
        INSERT INTO "Pin" (id, "userId", title, description, "dateConfidence", "allDay",
                           "utcStartDateTime", "utcCreatedDateTime")
        SELECT i, 80001, 'Migration fixture ' || i, repeat('Test description for a dated event. ', 5),
               'scheduled', false,
               timestamptz '2026-11-30 00:00:00+00' + i * interval '2 minutes',
               timestamptz '2026-11-29 12:00:00+00' + i * interval '2 minutes'
        FROM generate_series(first_id, first_id + 999) AS i;

        INSERT INTO "PinTag" ("pinId", name, kind, source, "utcCreatedDateTime")
        SELECT id, 'Topic ' || (id % 17), 'topic', 'user', "utcCreatedDateTime"
        FROM "Pin" WHERE id BETWEEN first_id AND first_id + 999
        ORDER BY id;

        INSERT INTO "PinConfidence" ("pinId", score)
        SELECT i, 75 + i % 25 FROM generate_series(first_id, first_id + 999) AS i
        ON CONFLICT ("pinId") DO UPDATE SET score = excluded.score;
        COMMIT;
    END LOOP;
END;
$seed$;

ANALYZE;

-- Without media or merchants every pin must have exactly one cache row.
DO $check$
BEGIN
    IF (SELECT count(*) FROM "Pin") <> 24000
       OR (SELECT count(*) FROM "PinTag") <> 24000
       OR (SELECT count(*) FROM "PinConfidence" WHERE score = 75 + "pinId" % 25) <> 24000 THEN
        RAISE EXCEPTION 'Unexpected migration fixture totals or scores';
    END IF;

    IF (SELECT count(*) FROM "PinBaseCache") <> 24000
       OR (SELECT count(DISTINCT id) FROM "PinBaseCache") <> 24000
       OR EXISTS (
           SELECT FROM "PinBaseCache"
           WHERE id NOT BETWEEN 1 AND 24000
              OR "userId" IS DISTINCT FROM 80001
              OR title IS DISTINCT FROM ('Migration fixture ' || id)
              OR "utcStartDateTime" IS DISTINCT FROM
                  (timestamptz '2026-11-30 00:00:00+00' + id * interval '2 minutes')
              OR tags #>> '{0,name}' IS DISTINCT FROM ('Topic ' || (id % 17))
       ) THEN
        RAISE EXCEPTION 'Missing, duplicate or stale migration fixture cache rows';
    END IF;
END;
$check$;

SELECT count(*) AS pins, min("utcStartDateTime") AS first_pin, max("utcStartDateTime") AS last_pin,
       (SELECT count(*) FROM "PinTag") AS topics,
       (SELECT count(*) FROM "PinConfidence") AS scores,
       (SELECT count(*) FROM "PinBaseCache") AS cached
FROM "Pin";
