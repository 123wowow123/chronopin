#!/bin/sh
# Sourced by test.sh. Local API responses only.
sql <<'SQL'
INSERT INTO "Pin"(id,"userId",title,"sourceUrl","utcStartDateTime") VALUES
(350005,17,'Market fixture','https://polymarket.com/event/fixture','2026-11-17');
INSERT INTO "PinReference"("pinId",url,confidence)
 VALUES (350005,'https://polymarket.com/event/fixture?alt=1',90),
        (350005,'https://kalshi.com/markets/space',91);
INSERT INTO "PinOutcomePhoto"("pinId",label,person,"imageUrl")
 VALUES (350005,'Renée','Renee','https://example.org/renee.jpg');
INSERT INTO "PinForecast"("pinId",outcome,reasoning) VALUES(350005,'Fixture forecast','Test reasoning');
INSERT INTO "PinMarketImpact"("pinId",weight,reason) VALUES(350005,2,'Fixture impact');
SQL
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
cd /fixtures
echo '{"https://polymarket.com/event/fixture":{"title":"Test odds","outcomes":[{"label":"RENEE","probability":0.65},{"label":"ANNA BELL","probability":0.34345},{"label":"Other","probability":0.00655}]},"https://kalshi.com/markets/space":{"title":"Test race","outcomes":[{"label":"Alice"},{"label":"Bob"},{"label":"Charlie"}]}}' >odds.json
echo '{"query":{"redirects":[{"from":"Anna Bell","to":"Anna"}],"pages":{"1":{"title":"Anna","fullurl":"https://en.wikipedia.org/wiki/Anna","original":{"source":"https://upload.wikimedia.org/anna.jpg?width=100"}}}}}' >wiki.json
"$RUN" markets:photo-ids | grep 350005
set -- markets:photo-gaps --odds odds.json --wiki wiki.json --ids 350005 --limit 1
"$RUN" "$@" --out market-gaps.json
grep '"remaining": 1' market-gaps.json
grep '"chance": 34.3' market-gaps.json
grep '"imageSource": "https://upload.wikimedia.org/anna.jpg"' market-gaps.json
if grep -q 'RENEE' market-gaps.json; then exit 1;fi
"$RUN" "$@" --skip 350005 | grep '"remaining": 0'
echo '{"pinId":350005,"labels":["ANNA BELL","Missing"]}' >labels.json
env -u DATABASE_URL "$RUN" markets:photo-leads --file labels.json --wiki wiki.json --out plan.json
grep 'photo-001.jpg' plan.json
grep 'Missing' plan.json
cp photodir/photo.png photo-001.jpg
mkdir market-images
"$RUN" markets:outcome-photos --file plan.json --input . --dir market-images --public-url https://example.org/thumb --apply
"$RUN" markets:outcome-photos --file plan.json --input . --dir market-images --public-url https://example.org/thumb --apply
"$RUN" backup:data --only public --dir /fixtures/market-snapshot >/dev/null
grep -q 'upload.wikimedia.org/anna.jpg' market-snapshot/seedOutcomePhotos.json
grep -q 'example.org/renee.jpg' market-snapshot/seedOutcomePhotos.json
grep -q 'Fixture forecast' market-snapshot/seedForecasts.json
grep -q 'Fixture impact' market-snapshot/seedMarketImpacts.json
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "PinOutcomePhoto" WHERE "pinId"=350005')" = 2 ]
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
"$RUN" markets:photo-batch --batch flags --ids 21047 >flag-plan
grep -q 'flagcdn.com/w640/fi.png' flag-plan
"$RUN" markets:photo-batch --batch lima >lima-plan
grep -q 'El Peruano' lima-plan
"$RUN" markets:photo-batch --batch infobox >art-plan
grep -q 'Wikipedia' art-plan
"$RUN" markets:photo-batch --batch all --ids 350005 --odds odds.json --wiki wiki.json >all-plan
grep -q '350005' all-plan
SCRIPT
