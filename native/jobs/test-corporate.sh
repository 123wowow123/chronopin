#!/bin/sh
# Sourced by test.sh. The inputs are generated PNGs, with no external downloads.
sql <<'SQL'
INSERT INTO "Company"(id,name) VALUES (350001,'TSMC'),(350002,'Walt Disney Pictures'),(350003,'Walt Disney Animation Studios');
INSERT INTO "Pin"(id,"companyId","userId",title,"utcStartDateTime")
SELECT id,id,17,name::text,'2026-11-01' FROM "Company" WHERE id BETWEEN 350001 AND 350003;
SQL
cli <<'SCRIPT'
cd /fixtures/photodir
export CHRONOPIN_OFFLINE=1
mkdir corporate
cp photo.png Kingswellstudio.JPG
cp photo.png Walt_Disney_Studios_in_1929.jpg
cp photo.png Tsmc_factory_hsinchu.JPG
echo '{"20746":350002,"20748":350003,"20751":350001}' >targets.json
echo '{"20746":350002,"20748":350001,"20751":350003}' >conflict.json
set -- company:media --input . --batch founding --dir corporate --prefix https://images.example.org/thumb
if "$RUN" "$@" --map conflict.json --apply; then exit 1;fi
"$RUN" "$@" --map targets.json | grep '3 photos would be added'
test ! -e corporate/company-founding
"$RUN" "$@" --map targets.json --apply | grep '3 photos added'
"$RUN" "$@" --map targets.json --apply | grep '0 photos added'
test -s corporate/company-founding/350001-*.jpg
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "PinMedium" l JOIN "Medium" m ON l."mediumId"=m.id WHERE l."pinId" BETWEEN 350001 AND 350003 AND m."authorName" IS NOT NULL AND m."authorUrl" LIKE $$https://commons.wikimedia.org/%$$ AND m."thumbWidth"=800 AND m."thumbHeight"=450')" = 3 ]
