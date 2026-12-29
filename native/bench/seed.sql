INSERT INTO "Pin"(id,"utcStartDateTime","utcCreatedDateTime","allDay","dateConfidence")
SELECT i, '2026-01-01 00:00:00+00'::timestamptz + (i/20)*interval '1 second',
       '2025-12-01 00:00:00+00', false, 'confirmed'
FROM generate_series(:low+1,:high) i;
INSERT INTO "PinBaseCache"(id,title,description,"utcStartDateTime","utcCreatedDateTime","allDay","userId","dateConfidence")
SELECT id,'Synthetic '||id,repeat('a',80),"utcStartDateTime","utcCreatedDateTime",false,1,'confirmed'
FROM "Pin" WHERE id > :low;
ANALYZE "Pin";
ANALYZE "PinBaseCache";
SELECT pg_size_pretty(pg_total_relation_size('"Pin"')+pg_total_relation_size('"PinBaseCache"'));
