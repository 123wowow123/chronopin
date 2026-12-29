-- Disposable schema, with normal application triggers and real relationships.
INSERT INTO "User"(id,"userName","firstName","lastName",email)
VALUES(80001,'@publisher','Fixture','Publisher','publisher@example.invalid');
INSERT INTO "Pin"(id,"userId",title,description,"dateConfidence","allDay","utcStartDateTime")
SELECT i,80001,'Timeline fixture '||i,repeat('Test description for a dated event. ',5),
       'scheduled',false,'2026-01-01'::timestamptz + i * interval '1 minute'
FROM generate_series(1,2048) i;
UPDATE "Pin" SET "parentId"=id-1 WHERE (id-1)%8<>0;
INSERT INTO "PinTag" ("pinId",name,kind,source)
SELECT id,'Topic '||id%17,'topic','user' FROM "Pin";
INSERT INTO "Medium"(id,"thumbName","thumbWidth","thumbHeight",type)
SELECT id, 'fixture-'||id||'.jpg',640,360,'1' FROM "Pin" WHERE id%2=0;
INSERT INTO "PinMedium"("pinId","mediumId") SELECT id,id FROM "Medium";
INSERT INTO "PinConfidence" ("pinId",score) SELECT id,75+id%25 FROM "Pin"
ON CONFLICT ("pinId") DO UPDATE SET score=excluded.score;
INSERT INTO "Favorite"("userId","pinId") SELECT u.id,p.id FROM "User" u CROSS JOIN "Pin" p
WHERE u.email='reader@example.invalid' AND p.id%5=0;
ANALYZE;
SELECT count(*) AS pins, count("parentId") AS children,
  (SELECT count(*) FROM "PinTag") AS tags,(SELECT count(*) FROM "PinMedium") AS media,
  (SELECT count(*) FROM "Favorite") AS favorites FROM "Pin";
