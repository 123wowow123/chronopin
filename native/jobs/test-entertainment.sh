#!/bin/sh
# Integration suite with its own disposable PostGIS and no external network.
# Provide a compiled jobs executable via JOBS_BINARY or the named Cargo volume.
set -eu
cd "$(dirname "$0")/../.."
name=cp-media-test-$$
db=$name-db
if [ -n "${JOBS_BINARY:-}" ]; then
    binary=$JOBS_BINARY:/jobs:ro
    exe=/jobs
else
    binary=${CARGO_VOLUME:-cp-native-build}:/build:ro
    exe=${JOBS_EXE:-/build/target/release/jobs}
fi
cleanup(){
    docker rm -f "$name-cli" "$db" >/dev/null 2>&1 || :
    docker network rm "$name" >/dev/null 2>&1 || :
    docker volume rm "$name" >/dev/null 2>&1 || :
}
docker network create --internal "$name" >/dev/null
trap cleanup EXIT
trap 'exit 1' INT TERM
docker volume create "$name" >/dev/null
docker run -d --rm --name "$db" --network "$name" --tmpfs /var/lib/postgresql/data:rw,size=768m \
    -e POSTGRES_DB=test -e POSTGRES_HOST_AUTH_METHOD=trust chronopin-postgis:17 >/dev/null
n=0
until docker exec "$db" pg_isready -h 127.0.0.1 -U postgres -d test >/dev/null 2>&1; do
    n=$((n+1))
    [ "$n" -lt 60 ] || exit 1
    sleep 1
done
sql(){ docker exec -i "$db" psql -v ON_ERROR_STOP=1 -U postgres -d test -At "$@"; }
docker run --rm -d --name "$name-cli" --network "$name" -v "$binary" \
      -v "$PWD/scripts/industry:/repo/scripts/industry:ro" \
      -v "$PWD/scripts/db/schema:/repo/scripts/db/schema:ro" \
      -v "$PWD/src/server/data:/repo/src/server/data:ro" \
      -v "$name:/fixtures" -w /repo -e "DATABASE_URL=postgres://postgres@$db/test" \
      -e CHRONOPIN_OFFLINE=1 -e SESSION_SECRET=test-secret-never-deployed -e "JOBS_REAL_BINARY=$exe" -e RUN=/fixtures/test-jobs alpine sleep infinity >/dev/null
. native/jobs/test-recorder.sh
cli(){ docker exec -i "$name-cli" sh -eu; }
cli <<'SCRIPT'
"$RUN" create:db
SCRIPT
sql <<'SQL'
INSERT INTO "User"(id,"userName","firstName","lastName",email)
VALUES (150,'example','Example','User','media@example.com');
INSERT INTO "Pin"(id,"userId",title,"dateConfidence","allDay","utcStartDateTime","sourceUrl")
VALUES (1,150,'Example','scheduled',true,'2026-10-08','https://store.steampowered.com/app/123/');
SELECT setval(pg_get_serial_sequence('"Pin"','id'),(SELECT max(id) FROM "Pin"));
UPDATE "Pin" SET "productName"='Example' WHERE id=1;
INSERT INTO "PinTag"("pinId",name,kind,source) VALUES (1,'Gaming','category','user');
SQL
. native/jobs/test-sentiment.sh
cli <<'SCRIPT'
cd /fixtures
echo '{"123":{"type":"game","name":"Example","comingSoon":true,"demo":124,"platforms":["windows"],"descriptors":[],"maturityRating":"E","price":10}}' >cache.json
"$RUN" players:backfill --plan plan.json --cache cache.json
printf '%s\n' '{"https://store.steampowered.com/app/123/":"<script type=\"application/ld+json\">{\"offers\":{\"priceCurrency\":\"USD\",\"price\":12}}</script>"}' >listing.json
cat > findings.json <<'DATA'
[{"pinId":1,"video":{"url":"https://www.youtube.com/watch?v=01234567890","authorName":"Example","authorUrl":"https://www.youtube.com/@example"},"episodes":{"episodeCount":2,"episodeStatus":"complete"},"ratings":[{"source":"IMDb","score":8,"scoreMax":10,"url":"https://www.imdb.com/title/tt1234567/"}],"awards":[{"body":"Example","award":"Best","year":2026,"work":"Example","result":"won","sourceUrl":"https://example.org/awards"}],"references":[{"title":"Example","url":"https://polymarket.com/event/example"}],"merchants":[{"label":"Fandango","url":"https://www.fandango.com/example"}],"market":{"site":"Metacritic","score":75,"url":"https://kalshi.com/example","settled":true}}]
DATA
echo '{"points":[{"pinId":1,"price":1,"elo":42,"year":2026}]}' >chart.json
echo "<table aria-labelledby=history><tr><th>Model<th>$(date -u '+%b %d, %Y')<th>Change<tr><td>16GB DDR4<td>\$50<td>+</table>" > prices.html
mkdir store
echo iVBORw0KGgoAAAANSUhEUgAAAyAAAAHCAQAAAAA/GJBlAAAAQ0lEQVR4nO3BgQAAAADDoPlTX+EAVQEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAvAaxigABBuORigAAAABJRU5ErkJggg== | base64 -d >fixture.png
echo '[{"pinId":1,"pageUrl":"https://example.org/story","imageUrl":"https://example.org/photo.png","credit":"Example","file":"fixture.png"}]' >images.json
echo '[{"pinId":1,"blurb":"Example blurb","rating":{"score":8,"max":10,"source":"Example"}}]' >blurbs.json
echo '{"1":[{"metric":"units","value":20,"sourceUrl":"https://example.org/sales"}]}' >sales.json
echo '[{"pinId":1,"low":140,"high":160,"currency":"USD"}]' >resorts.json
echo '[{"sourceUrl":"https://store.steampowered.com/app/123/","charts":[{"title":"Throughput","unit":"items","bars":[{"label":"First","value":10},{"label":"Second","value":15}]}],"tables":[]}]' >perf.json
echo '{"pinId":1,"tables":[{"title":"Meter","columns":["A","B"],"rows":[["x","y"]],"display":"tiles"}]}' >tiles.json
echo 'Verified test summary' >summary.txt
for i in 1 2; do
 "$RUN" tags:product-lifecycle --apply
 "$RUN" hardware:perf --file perf.json --apply
 "$RUN" models:perf-tiles --file tiles.json --apply
 "$RUN" products:blurbs --file blurbs.json --apply
 "$RUN" sales:rows --file sales.json --apply
 "$RUN" hotels:prices --file resorts.json --apply
 "$RUN" summarize:set --pin 1 --file summary.txt --apply
 echo '{"pinId":1,"photos":[{"file":"fixture.png","label":"Test","person":"A Person","authorName":"Source","authorUrl":"https://example.org/source"}]}' >outcome.json
 "$RUN" markets:outcome-photos --file outcome.json --input . --dir store --public-url https://img.chronopin.com/thumb --apply
 "$RUN" media:top-up --file images.json --dir store --apply
 "$RUN" players:backfill --apply plan.json
 "$RUN" merchants:steam --cache cache.json --apply
 "$RUN" games:info --cache cache.json --apply
 "$RUN" merchants:prices --file listing.json --all --apply
 for cmd in media:screen games:markets media:awards media:score-markets merchants:movies; do
   "$RUN" "$cmd" --file findings.json --apply
 done
 "$RUN" models:frontier-tag --file chart.json --apply
 "$RUN" jobs:prices --file prices.html --feed ram --apply
done
echo '{"pins":{"https://store.steampowered.com/app/123/":[{"id":52}]}}' >cached-pins.json
 "$RUN" markets:mirror-photos --ids 1 --input store --public-url https://example.org/thumb --cache cached-pins.json --out mirror.json
grep -q '/api/pins/52/outcome-photos' mirror.json
 "$RUN" summarize:dump --out dump.json
grep -q 'Verified test summary' dump.json
echo '[{"pinId":1,"blurb":"Should roll back"},{"pinId":2,"blurb":""}]' >invalid.json
if "$RUN" products:blurbs --file invalid.json --apply; then exit 1; fi
"$RUN" models:personality --out panels.json
grep -q 'AA-PersonalityBench' panels.json
"$RUN" products:review-audit --out audit.json
grep -q 'PinCriticReview' audit.json
echo '<ul><li>Current</li></ul>' >before.txt
"$RUN" summarize:set --pin 1 --file before.txt --apply
echo '[{"id":1,"title":"Example","longFormSummary":"<ul><li>Credit: Example</li></ul>Part of the Nintendo series catalog"}]' >credits.json
"$RUN" jobs:restore-credits --ids 1 --file credits.json --apply
"$RUN" jobs:restore-series --ids 1 --file credits.json --apply
printf '[{"id":1,"longFormSummary":"<ul><li>%0901d</li></ul>","addReferences":[{"url":"https://example.org/three","confidence":80}]}]' 1 >draft.json
"$RUN" jobs:thin-drafts --ids 1 --file draft.json --apply
"$RUN" summarize:dump --out after.json
grep -q 'Credit: Example' after.json
grep -q 'Nintendo series catalog' after.json
echo '<item><title>Example</title><ht:approx_traffic>200+</ht:approx_traffic></item>' >trend.xml
"$RUN" trends:discover --all --file trend.xml
echo '<h3 id="2026-02-02-name">Ends</h3><table><tr><td>May 3, 2026</td><td>Model-X</td></tr></table>' >retire.html
"$RUN" ai:retirements --file retire.html --from 2026-01-01
echo '{"markets":[{"event_ticker":"KXWTI-26DEC31","close_time":"2026-12-31T17:00:00Z","expiration_value":"60","status":"finalized"}]}' >oil.json
"$RUN" commodities:oil --file oil.json
"$RUN" series:attach --source fred --series CPIAUCSL --id 1 --remove --apply
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT EXISTS (SELECT 1 FROM "PinTag" WHERE name='Announced'), 'lifecycle';
 ASSERT (SELECT count(*) FROM "PinSales")=1, 'sales';
 ASSERT EXISTS(SELECT 1 FROM "ProductBlurb" WHERE blurb='Example blurb'), 'rollback';
 ASSERT EXISTS(SELECT 1 FROM "Pin" WHERE "priceUpperBound"=160), 'resort';
 ASSERT (SELECT count(*) FROM "PinPerf" WHERE tables->0->>'display'='tiles' AND jsonb_array_length(charts)=1)=1, 'hardware';
 ASSERT (SELECT count(*) FROM "PinOutcomePhoto")=1, 'outcomes';
 ASSERT (SELECT count(*) FROM "PinSteamApp")=2, 'game and demo';
 ASSERT (SELECT count(*) FROM "Merchant")=2, 'stores';
 ASSERT EXISTS(SELECT 1 FROM "Merchant" WHERE label='Steam' AND price=12), 'Steam price';
 ASSERT (SELECT count(*) FROM "PinGameInfo")=1, 'game info';
 ASSERT (SELECT count(*) FROM "PinRating")=2, 'ratings';
 ASSERT (SELECT count(*) FROM "PinReference")=2, 'market';
 ASSERT (SELECT count(*) FROM "PinAward")=1, 'award';
 ASSERT (SELECT count(*) FROM "PinMedium")=2, 'video';
 ASSERT (SELECT "episodeCount" FROM "Pin" WHERE id=1)=2, 'episodes';
 ASSERT (SELECT count(*) FROM "PinTag" WHERE name='Frontier Model')=1, 'model';
 ASSERT EXISTS(SELECT 1 FROM "IndustryForecast" WHERE slug='pc-retail-ram' AND jsonb_array_length(snapshot::jsonb->0->'points')=1), 'history';
END $$;
SQL
cli <<'SCRIPT'
cd /fixtures
cat >review.json <<'DATA'
[{"table":"PinCriticReview","pinSourceUrl":"https://store.steampowered.com/app/123/","reviews":[{"title":"Review","url":"https://example.org/review","quote":"Example","publishedDate":"2026-01-02"}]}]
DATA
"$RUN" products:pictures-load --apply
"$RUN" products:pictures-load --apply
for key in ciders mainland awards innovation; do
 "$RUN" products:batch --batch "$key" --user-id 150 --apply
 "$RUN" products:batch --batch "$key" --user-id 150 --apply
done
SCRIPT
sql <<'SQL'
INSERT INTO "PinCriticReview" ("pinId",reviews,source) VALUES(1,'[{"url":"https://example.org/review","sentiment":0.5}]','session');
SQL
cli <<'SCRIPT'
cd /fixtures
"$RUN" products:review-replay --file review.json --apply
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT (SELECT count(*) FROM "CompetitorPicture")>500, 'competitors';
 ASSERT (SELECT count(*) FROM "Pin")=49, '48 product pins';
 ASSERT EXISTS (SELECT FROM "PinCriticReview" WHERE "pinId"=1 AND reviews->0->>'sentiment'='0.5' AND reviews->0->>'publishedDate'='2026-01-02'), 'preserve sentiment';
END $$;
SQL
sql <<'SQL'
INSERT INTO "Pin"(id,"userId",title,"dateConfidence","allDay","utcStartDateTime","sourceUrl")
VALUES (1965,150,'spotify','scheduled',true,'2026-11-11','https://polymarket.com/event/top-spotify-artist-2026');
INSERT INTO "Pin"(id,"userId",title,"dateConfidence","allDay","utcStartDateTime","sourceUrl")
VALUES (20928,150,'eurovision','scheduled',true,'2026-11-11','https://polymarket.com/event/eurovision-asia-winner-2026');
INSERT INTO "Pin"(id,"userId",title,"dateConfidence","allDay","utcStartDateTime","sourceUrl")
VALUES (20934,150,'jayz','scheduled',true,'2026-11-11','https://polymarket.com/event/what-songs-will-be-played-at-the-2027-big-game-halftime-show');
SQL
cli <<'SCRIPT'
cd /fixtures
mkdir contest
cp fixture.png contest/artists.png
cp fixture.png contest/ESC_Asia_Trophy_04.jpg
cp fixture.png contest/ESCAsia_RunningOrder_16x9.png
cp fixture.png contest/thinla_asia_26_r1_1.jpg
cp fixture.png contest/featured.jpg
cp fixture.png contest/sofi.jpg
for pass in 1 2; do
 for batch in jayz eurovision spotify; do
  "$RUN" markets:contenders --batch "$batch" --input contest --dir /fixtures/store --public-url https://example.org/img --apply
 done
done
if "$RUN" markets:contenders --batch spotify --pin 1 --apply; then exit 1; fi
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT (SELECT count(*) FROM "PinCandidate")=46, 'market contenders';
 ASSERT (SELECT count(*) FROM "PinMedium" WHERE "pinId" IN (1965,20928,20934))=6, 'contest images';
END $$;
SQL

. native/jobs/test-daily-media.sh

. native/jobs/test-seed-paths.sh

. native/jobs/test-predictions.sh

. native/jobs/test-media-controls.sh
record_results
