#!/bin/sh
# Integration suite with its own disposable PostGIS and no external network.
# Provide a compiled jobs executable via JOBS_BINARY or the named Cargo volume.
set -eu
cd "$(dirname "$0")/../.."
name=cp-jobs-test-$$
db=$name-db
if [ -n "${JOBS_BINARY:-}" ]; then
    binary=$JOBS_BINARY:/jobs:ro
    exe=/jobs
else
    binary=${CARGO_VOLUME:-cp-native-build}:/build:ro
    exe=/build/${JOBS_BUILD_TARGET:-target/release}/jobs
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
docker run -d --rm --name "$db" --network "$name" --network-alias cp-rust-test-db --tmpfs /var/lib/postgresql/data:rw,size=768m \
    -e POSTGRES_DB=test -e POSTGRES_HOST_AUTH_METHOD=trust chronopin-postgis:17 >/dev/null
n=0
until docker exec "$db" pg_isready -h 127.0.0.1 -U postgres -d test >/dev/null 2>&1; do
    n=$((n+1))
    [ "$n" -lt 60 ] || exit 1
    sleep 1
done
sql(){ docker exec -i "$db" psql -v ON_ERROR_STOP=1 -U postgres -d test -At "$@"; }
docker run --rm -d --name "$name-cli" --network "$name" -v "$binary" \
      -v "$PWD/scripts/hotels:/repo/scripts/hotels:ro" \
      -v "$PWD/scripts/restaurants:/repo/scripts/restaurants:ro" \
      -v "$PWD/docs/restaurant-china-guides.json:/repo/docs/restaurant-china-guides.json:ro" \
      -v "$PWD/scripts/industry:/repo/scripts/industry:ro" \
      -v "$PWD/scripts/db/schema:/repo/scripts/db/schema:ro" \
      -v "$PWD/src/server/data:/repo/src/server/data:ro" \
      -v "$name:/fixtures" -w /repo -e "DATABASE_URL=postgres://postgres@cp-rust-test-db/test" \
      -e SESSION_SECRET=test-secret-never-deployed -e "JOBS_REAL_BINARY=$exe" -e RUN=/fixtures/test-jobs alpine sleep infinity >/dev/null
. native/jobs/test-recorder.sh
cli(){ docker exec -i "$name-cli" sh -eu; }
cli <<'SCRIPT'
"$RUN" create:db
"$RUN" create:db | grep '0 files applied'
if CHRONOPIN_ENV=production "$RUN" db:reset; then exit 1; fi
"$RUN" db:check-estimated-location
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "schemaMigrations"')" -eq "$(find scripts/db/schema -name '[0-9]*_*.sql' | wc -l)" ]
[ "$(sql -c 'SELECT count(*) FROM "RestaurantContent"')" -gt 300 ]
sql <<'SQL'
INSERT INTO "User"(id,"userName","firstName","lastName",email)
VALUES (150,'test','Test','User','test@example.com'),(151,'tester','Temporary','User','e2e-12@example.com');
INSERT INTO "Pin"(id,"userId",title,"dateConfidence","allDay","utcStartDateTime","sourceUrl","productName")
VALUES (1,150,'Example','scheduled',true,'2026-10-08','https://source.org','Product'),
(2,151,'Temporary','scheduled',true,'2026-10-08',null,null);
INSERT INTO "JobRun" ("jobId",slot,trigger,status,actions) VALUES ('test','a','manual','ok','[{"tool":"record_sentiment"}]');
INSERT INTO "Source"(id,"urlKey",url,kind,"wikiVersion") VALUES
 (1,'example.org','https://example.org','web',0),(2,'other.org','https://other.org','web',1);
CREATE TABLE "BackupCase"(id serial PRIMARY KEY, amount numeric(28,6), stamp timestamptz, point geography(Point,4326), note text, token text GENERATED ALWAYS AS (upper(note)) STORED);
INSERT INTO "BackupCase" VALUES(57,12345678901234567890.123456,'0221-01-01 BC','SRID=4326;POINT(-111.9594285 33.3356129)',E'line 1\nline 2');
DELETE FROM "PinBaseCache" WHERE id=1;
SQL
hash=$(sql -c 'SELECT md5(row_to_json(t)::text) FROM "BackupCase" t')
cli <<'SCRIPT'
if "$RUN" db:check-pin-cache; then exit 1;fi
"$RUN" db:check-pin-cache --fix
"$RUN" db:check-pin-cache --rebuild
"$RUN" jobs:export 1 | grep record_sentiment
"$RUN" references:list --below=2 --batch 0 --of 1 --out /fixtures/missing.json
grep Example /fixtures/missing.json
if grep Temporary /fixtures/missing.json; then exit 1;fi
"$RUN" references:apply --id=1 --refs='[{"url":"https://test.org","confidence":90,"startDate":"2026-10-09","endDate":"2026-10-10"}]'
"$RUN" references:reasoning:list | grep '2026-10-11'
"$RUN" references:reasoning:apply --items='[{"id":1,"reasoning":"test"}]' | grep 'Updated 1'
"$RUN" references:reasoning:apply --items='[{"id":1,"reasoning":"do not overwrite"}]' | grep 'Updated 0'
"$RUN" e2e:product-pin | grep '^1$'
"$RUN" e2e:setting put demo '{"value":{"hello":"world"},"userId":150,"utcUpdatedDateTime":"2026-05-18T00:00:00Z"}'
"$RUN" e2e:setting get demo | grep hello
"$RUN" e2e:setting put demo null
"$RUN" e2e:setting get demo | grep '^null$'
if "$RUN" e2e:admin test@example.com; then exit 1; fi
"$RUN" e2e:admin e2e-12@example.com
"$RUN" e2e:verify-link e2e-12@example.com | grep -q '^/auth/verify-email?token='
"$RUN" clean:e2e --dry-run
"$RUN" clean:e2e
"$RUN" search:index:db --dry-run | grep '1 pins'
echo '[{"id":23,"title":"fixture"}]' >/fixtures/seeds.json
"$RUN" search:refresh --dry-run --pinfile /fixtures/seeds.json
mkdir -p /fixtures/results/wikis
echo '{"unusable":"no content"}' >/fixtures/results/wikis/1.json
cp /fixtures/results/wikis/1.json /fixtures/results/wikis/2.json
"$RUN" wiki:mark-unusable --dir /fixtures --dry-run
"$RUN" wiki:mark-unusable --dir /fixtures
"$RUN" backup:tables --dir /fixtures/db >/dev/null
"$RUN" backup:tables --dir /fixtures/db --only BackupCase
"$RUN" backup:tables --dir /fixtures/partial --only BackupCase
if "$RUN" backup:tables --restore --dir /fixtures/partial --only User; then exit 1;fi
SCRIPT
[ "$(sql -c 'SELECT id FROM "User"')" = 150 ]
[ "$(sql -c 'SELECT id FROM "Source" WHERE attempts=3')" = 1 ]
sql -c 'DELETE FROM "BackupCase"'
cli <<'SCRIPT'
"$RUN" backup:tables --restore --dir /fixtures/db >/dev/null
"$RUN" db:check-pin-cache
SCRIPT
[ "$(sql -c 'SELECT md5(row_to_json(t)::text) FROM "BackupCase" t')" = "$hash" ]
[ "$(sql -c 'INSERT INTO "BackupCase" DEFAULT VALUES RETURNING id' | head -1)" = 58 ]
sql <<'SQL'
INSERT INTO "Company"(id,name) VALUES (54321,'Model Test');
INSERT INTO "Pin"(id,"userId","companyId",title,"dateConfidence","allDay","utcStartDateTime","sourceUrl")
SELECT n,150,54321,t,'scheduled',true,'2026-10-08','https://source.org/'||n
FROM (VALUES (101,'GPT-5'),(102,'GPT-5.2 Thinking'),(103,'GPT-5.1'),(104,'GPT-5 mini')) AS models(n,t);
SQL
cli <<'SCRIPT'
"$RUN" threads:models | grep '2 pins would change'
"$RUN" threads:models --apply | grep '2 pins threaded'
"$RUN" threads:models | grep '0 pins would change'
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "Pin" WHERE id IN (102,103) AND "parentId"=101')" = 2 ]
cli <<'SCRIPT'
"$RUN" db:reset >/dev/null
cd /fixtures
for f in aphelion solstice equinox perihelion religiousDays; do echo '[]' >"$f.json"; done
echo '[{"title":"Aphelion","utcStartDateTime":"7/4/2001 13:37"}]' >aphelion.json
"$RUN" create:data --only calendar --dir /fixtures
"$RUN" create:data --only calendar --dir /fixtures | grep 'inserted: 0'
echo '[{"id":17,"userName":"example","firstName":"Ex","lastName":"Ample","password":"must-not-load"}]' >seedUsersPublic.json
echo '[{"id":9,"name":"Test","parentCompanyId":10},{"id":10,"name":"Fixture Parent","utcCreatedDateTime":"2020-01-01"}]' >seedCompanies.json
echo '[{"id":31,"companyId":9,"title":"Old","user":{"id":17},"utcStartDateTime":"-002560-01-01T00:00:00.000Z","latitude":29.9,"longitude":31.1,"media":[{"id":52,"type":"3","weight":0.375}],"references":[{"id":53,"url":"https://example.org","confidence":80}]}]' >seedPins.json
echo '[{"id":2,"pinId":31,"name":"Demo","kind":"topic","source":"user"}]' >seedTags.json
"$RUN" create:data --only public --dir /fixtures
if "$RUN" create:data --only public --dir /fixtures; then exit 1;fi
"$RUN" db:check-pin-cache
echo '[{"pinId":31,"locale":"fr","title":"Ancien","sourceHash":"0123456789abcdef0123456789abcdef01234567"}]' >seedTranslations.json
"$RUN" create:data --only translations --dir /fixtures
"$RUN" backup:data --only translations --dir /fixtures/saved
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "Company" WHERE id=9 AND "parentCompanyId"=10 AND "utcCreatedDateTime" IS NOT NULL')" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "User" WHERE id=17 AND password IS NULL')" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "Pin" p JOIN "PinMedium" m ON m."pinId"=p.id WHERE p.id=31 AND m."mediumId"=52 AND ST_Y(p.location::geometry)=29.9 AND extract(year from p."utcStartDateTime")=-2561')" = 1 ]
sql -c 'DELETE FROM "PinTranslation"'
cli <<'SCRIPT'
"$RUN" create:data --only translations --dir /fixtures/saved
SCRIPT
[ "$(sql -c 'SELECT title FROM "PinTranslation"')" = Ancien ]
sql <<'SQL'
INSERT INTO "User"(id,"userName","firstName","lastName",email) VALUES (19,'test19','Ex','Two','e2e-19@example.com'),(20,'partner','Ex','Three','example@invalid.test');
INSERT INTO "Conversation"(id,"userLowId","userHighId") VALUES(1,17,20),(2,17,19);
INSERT INTO "Message"(id,"conversationId","senderId",body) VALUES (1,1,17,'keep me'),(2,2,17,'discard');
INSERT INTO "Source"(id,"urlKey",url,kind,text) VALUES (27,'example.test','https://example.test','web','offline body');
INSERT INTO "PinSource"("pinId","sourceId",role) VALUES(31,27,'source');
SQL
cli <<'SCRIPT'
mkdir -p /fixtures/scripts/backup
for f in aphelion solstice equinox perihelion religiousDays; do cp /fixtures/"$f.json" /fixtures/scripts/backup/; done
if "$RUN" backup:data --dir /fixtures/skipped --calendar-dir /fixtures/absent; then exit 1;fi
test ! -e /fixtures/skipped
"$RUN" backup:data --dir /fixtures/snapshot --calendar-dir /fixtures/scripts/backup
if "$RUN" backup:data --dir /fixtures/snapshot; then exit 1;fi
if grep -q 'password' /fixtures/snapshot/seedUsersPublic.json; then exit 1;fi
"$RUN" db:reset >/dev/null
"$RUN" db:refresh --dir /fixtures/snapshot
"$RUN" db:check-pin-cache
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "User"')" = 2 ]
[ "$(sql -c 'SELECT body FROM "Message"')" = 'keep me' ]
[ "$(sql -c 'SELECT weight FROM "PinMedium" WHERE "mediumId"=52 AND "pinId"=31')" = '0.375' ]
[ "$(sql -c 'SELECT text FROM "Source" WHERE id=27')" = 'offline body' ]
[ "$(sql -c 'SELECT title FROM "PinTranslation"')" = Ancien ]
cli <<'SCRIPT'
mkdir -p /fixtures/docs/okf
echo '# Fixture' > /fixtures/docs/okf/fixture.md
"$RUN" jobs:run --all --jobs news --prepare --out /fixtures
test -s /fixtures/job-full.mcp.json
CHRONOPIN_ROOT=/fixtures "$RUN" jobs:mcp --all --jobs news >/fixtures/replies <<'RPC'
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"begin_job","arguments":{"jobId":"news"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"record_learning","arguments":{"topic":"fixture","text":"local only"}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mark_revisit","arguments":{"pinId":31,"reason":"check date"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"revisit_queue","arguments":{}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"resolve_revisit","arguments":{"pinId":31,"resolution":"verified"}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"read_okf","arguments":{"path":"fixture.md","search":"fixture"}}}
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"category_coverage","arguments":{}}}
{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"trending_categories","arguments":{}}}
{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"most_viewed_pins","arguments":{}}}
{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"recent_comments","arguments":{}}}
{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"pins_this_week","arguments":{}}}
{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"pins_changed_since_last_run","arguments":{}}}
{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"soft_dated_soon","arguments":{}}}
{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"low_confidence_pins","arguments":{}}}
{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"tagged_pins","arguments":{"tag":"Demo"}}}
{"jsonrpc":"2.0","id":16,"method":"tools/call","params":{"name":"find_pins","arguments":{"text":"Old"}}}
{"jsonrpc":"2.0","id":17,"method":"tools/call","params":{"name":"get_pin","arguments":{"pinId":31}}}
{"jsonrpc":"2.0","id":19,"method":"tools/call","params":{"name":"industry_forecast_status","arguments":{}}}
{"jsonrpc": "2.0", "id": 20, "method": "tools/call", "params": {"name": "company_coverage", "arguments": {"names": ["Demo"]}}}
{"jsonrpc": "2.0", "id": 21, "method": "tools/call", "params": {"name": "active_user_places", "arguments": {}}}
{"jsonrpc": "2.0", "id": 22, "method": "tools/call", "params": {"name": "traffic_places", "arguments": {}}}
{"jsonrpc": "2.0", "id": 23, "method": "tools/call", "params": {"name": "thin_pins", "arguments": {}}}
{"jsonrpc": "2.0", "id": 24, "method": "tools/call", "params": {"name": "horoscopes_needed", "arguments": {}}}
{"jsonrpc": "2.0", "id": 25, "method": "tools/call", "params": {"name": "save_horoscope", "arguments": {"day": "2026-10-01", "text": "Fixture", "sign": "virgo"}}}
{"jsonrpc": "2.0", "id": 26, "method": "tools/call", "params": {"name": "pending_sentiment", "arguments": {}}}
{"jsonrpc": "2.0", "id": 27, "method": "tools/call", "params": {"name": "record_sentiment", "arguments": {"pins": [{"id": 31, "textHash": "stale", "sentiment": 1}]}}}
{"jsonrpc":"2.0","id":18,"method":"tools/call","params":{"name":"finish_job","arguments":{"report":"test completed"}}}
RPC
if grep '"isError":true' /fixtures/replies; then exit 1;fi
test "$(wc -l </fixtures/replies)" -eq 27
"$RUN" jobs:run --job monthly --prepare --out /fixtures
test -s /fixtures/job-2.md
if "$RUN" jobs:run --job weekly --prepare --out /fixtures; then exit 1;fi
echo '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"find_pins","arguments":{"text":"Old"}}}' | "$RUN" jobs:mcp --follow | grep Old
"$RUN" jobs:run --finish 2
if "$RUN" jobs:run --finish 2; then exit 1;fi
SCRIPT
[ "$(sql -c "SELECT count(*) FROM \"JobRun\" WHERE status='ok'")" = 2 ]
[ "$(sql -c 'SELECT jsonb_array_length(actions) FROM "JobRun" WHERE id=1')" = 3 ]
sql <<'SQL'
INSERT INTO "Person"(id,name,slug,"wikiUrl") VALUES(55555,'Demo','demo','https://example.org/demo');
SQL
cli <<'SCRIPT'
"$RUN" people:link-pins --dry-run | grep '1 pin links found'
"$RUN" people:link-pins | grep '1 pin links made'
"$RUN" people:link-pins | grep '0 pin links made'
echo '[{"id":55555,"name":"Demo","note":"Some records were blocked"}]' >/fixtures/notes.json
"$RUN" people:notes /fixtures/notes.json --topic legal --date 2026-03-01
echo '[{"name":"Demo","contribution":{"kind":"law","reference":"Demo 1","title":"Demo law","sourceUrl":"https://example.org/law","impact":{"scores":{"growth":1},"confidence":"low","evidenceUrl":"https://example.org/study"}}}]' >/fixtures/contributions.json
"$RUN" people:add-assessed /fixtures/contributions.json | grep '1 entries saved'
echo '[{"name":"Demo","contribution":{"reference":"Demo 1"},"impact":{"scores":{"growth":2},"confidence":"high","evidenceUrl":"https://example.org/other"}}]' >/fixtures/assess.json
"$RUN" people:assess /fixtures/assess.json | grep '1 entries saved'
"$RUN" people:wiki --id 55555 --out /fixtures/wiki
grep 'Demo law' /fixtures/wiki/people/demo.md
echo '[{"filingId":"one","sourceUrl":"https://example.org/disclosure.pdf","filedDate":"2026-10-02","rows":[{"type":"purchase","desc":"Test company","date":"2026-09-22","amount":"$1,001 - $15,000"}]}]' >/fixtures/filings.json
"$RUN" people:oge-transcribed --file /fixtures/filings.json --person Demo | grep '1 inserted'
"$RUN" people:oge-transcribed --file /fixtures/filings.json --person Demo | grep '0 inserted'
SCRIPT
[ "$(sql -c 'SELECT coverage FROM "PersonResearchNote" WHERE "personId"=55555')" = partial ]
[ "$(sql -c 'SELECT "impactConfidence" FROM "PersonContribution" WHERE "personId"=55555')" = high ]
[ "$(sql -c 'SELECT count(*) FROM "PersonSource" WHERE "personId"=55555')" = 3 ]
[ "$(sql -c 'SELECT "amountHigh" FROM "PersonTrade" WHERE "personId"=55555')" = 15000 ]
cli <<'SCRIPT'
echo '[{"name":"A New Researcher","role":"other","religion":"unsupported","wikiUrl":"https://example.org/profile","earnings":[{"label":"Salary","year":2020,"amount":9999,"sourceUrl":"https://example.org/income"}],"trips":[{"destination":"Rome","startDate":"2019-01-01"}]}]' >/fixtures/apply.json
"$RUN" people:apply /fixtures/apply.json --dry-run | grep '1 profiles checked'
"$RUN" people:apply /fixtures/apply.json
"$RUN" people:apply /fixtures/apply.json
echo '[{"id":55555,"name":"Demo","educationLevel":2.6,"educationSourceUrl":"https://example.org/degree","earnings":[{"year":2022,"amount":100,"sourceUrl":"https://example.org/return"}]}]' >/fixtures/gaps.json
"$RUN" people:gap /fixtures/gaps.json
"$RUN" people:gap /fixtures/gaps.json
echo '[{"id":55555,"name":"Demo","mattersChecked":true,"matters":[{"sourceUrl":"https://example.org/filing","title":"Test entry","status":"dismissed"}],"axes":{"standing":{"score":2,"confidence":"medium","evidenceUrl":"https://example.org/standing"}}}]' >/fixtures/radar.json
"$RUN" people:radar /fixtures/radar.json
"$RUN" people:radar /fixtures/radar.json
SCRIPT
[ "$(sql -c "SELECT count(*) FROM \"Person\" WHERE slug='a-new-researcher' AND religion IS NULL")" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "PersonEarning" WHERE "personId"=55555')" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "PersonMatter" WHERE "personId"=55555')" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "PersonPhase" WHERE "personId"=55555')" = 1 ]
sql <<'SQL'
UPDATE "Medium" SET "thumbName"='demo.png' WHERE id=52;
SQL
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
mkdir thumb
echo 'iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAIAAAASFvFNAAAAEElEQVR4nGNwSeuAIAY4CwBGNActzpGmHAAAAABJRU5ErkJggg==' | base64 -d >thumb/demo.png
"$RUN" thumbs:pull --dry-run --dir thumb | grep "Would create s/demo.png"
"$RUN" thumbs:small --dir thumb | grep '1 made'
"$RUN" thumbs:small --dir thumb | grep '1 present'
"$RUN" thumbs:cards --dir thumb --pin-ids 31 | grep '1 made'
"$RUN" thumbs:cards --dir thumb --pin-ids 31 | grep '1 present'
test -s thumb/s/demo.png
mkdir target-thumbs
"$RUN" thumbs:push --dir thumb --to target-thumbs | grep 'Would copy s/demo.png'
test ! -e target-thumbs/s/demo.png
echo keep >target-thumbs/demo.png
"$RUN" thumbs:push --dir thumb --to target-thumbs --apply | grep '1 copied'
grep keep target-thumbs/demo.png
cmp thumb/s/demo.png target-thumbs/s/demo.png
"$RUN" thumbs:push --dir thumb --to target-thumbs --apply | grep '0 copied'
"$RUN" warm --base https://example.org --dry-run | grep 'api/pins/tag-counts?created_within=1m'
if "$RUN" warm --base http://example.org --dry-run; then exit 1; fi
test -s thumb/card/v1/demo.png
"$RUN" images:prepared --dir thumb --prefix root --dry-run | grep '3 missing'
test ! -d thumb/r
"$RUN" images:prepared --dir thumb | grep '3 made and verified'
"$RUN" images:prepared --dir thumb | grep '0 made and verified'
test -s thumb/r/v1/240/demo.png.webp
mv thumb/demo.png ./demo.png
"$RUN" images:prepared --dir thumb | grep '3 orphaned'
test -s thumb/r/v1/240/demo.png.webp
"$RUN" images:prepared --dir thumb --prune | grep '3 deleted'
test ! -e thumb/r/v1/240/demo.png.webp
test -s thumb/card/v1/demo.png
SCRIPT
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
"$RUN" industry:forecasts --dry-run
"$RUN" industry:forecasts
"$RUN" industry:forecasts
cd /fixtures
echo '{"B300":{"data":[{"timestamp":"2026-12-01","index_value":3},{"timestamp":"2026-12-02","index_value":4}]}}' >gpu.json
"$RUN" industry:ornn --file gpu.json
echo '{"B300":{"data":[{"timestamp":"2026-12-02","index_value":5},{"timestamp":"2026-12-03","index_value":6}]}}' >gpu.json
"$RUN" industry:ornn --file gpu.json | grep '"days":3'
echo '{"B300":{"data":[{"timestamp":"2026-12-03","index_value":10000}]}}' >gpu.json
if "$RUN" industry:ornn --file gpu.json;then exit 1;fi
{
echo '{"tokenVolumes":['
for metric in token_volume token_spend;do
  for day in 06 13;do
    for maker in openai google anthropic;do
      echo "{\"period_end\":\"2026-12-$day\",\"metric_key\":\"$metric\",\"model_maker\":\"$maker\",\"metric_value\":3},"
    done
  done
done
echo '{}],"tokenPrices":['
for maker in openai blend anthropic;do
  for day in 06 13;do
    echo "{\"usage_date\":\"2026-12-$day\",\"token_type\":\"all_tokens\",\"series_key\":\"$maker\",\"price_per_million\":0.77},"
  done
done
echo '{}]}'
} >ramp.json
"$RUN" industry:ramp --file ramp.json | grep '"weeks":2'
SCRIPT
sql <<'SQL'
DO $$
BEGIN
IF (SELECT snapshot#>>'{0,points,2,value}' FROM "IndustryForecast" WHERE slug='ornn-gpu-rental-price')::numeric IS DISTINCT FROM 6 THEN RAISE EXCEPTION 'Corrupt GPU history';END IF;
IF (SELECT snapshot#>>'{0,points,0,value}' FROM "IndustryForecast" WHERE slug='ramp-token-volume')::numeric IS DISTINCT FROM 9 THEN RAISE EXCEPTION 'Wrong token total';END IF;
END $$;
SQL
sql <<'SQL'
UPDATE "Pin" SET description='Nominated at the 97th Academy Awards.',"sourceUrl"='https://polymarket.com/event/test',"dateConfidence"='estimated' WHERE id=31;
INSERT INTO "PinTag"("pinId",name,kind,source) VALUES(31,'Polymarket','topic','user'),(31,'Old','topic','auto');
SQL
cli <<'SCRIPT'
"$RUN" tags:sync --pin 31 --dry-run | grep '1 would change'
"$RUN" tags:sync --pin 31 --pin 99999 | grep '1 changed'
"$RUN" tags:sync --pin 31 | grep '0 changed'
"$RUN" db:check-pin-cache
SCRIPT
sql <<'SQL'
DO $$
BEGIN
IF (SELECT count(*) FROM "PinTag" WHERE "pinId"=31 AND source='auto')<>2 OR NOT EXISTS(SELECT 1 FROM "PinTag" WHERE "pinId"=31 AND kind='nomination' AND name='Academy Awards 2025 Nominee') OR NOT EXISTS(SELECT 1 FROM "PinTag" WHERE "pinId"=31 AND source='user' AND name='Polymarket') THEN RAISE EXCEPTION 'Wrong tags'; END IF;
END $$;
SQL
sql <<'SQL'
INSERT INTO "PinAd"(id,"pinId",asin,url,title) VALUES(1,31,'B123456789','https://www.amazon.com/dp/B123456789','abc');
INSERT INTO "HolidayAd"(id,holiday,asin,url,title,tier) VALUES(2,'diwali','B123456789','https://www.amazon.com/dp/B123456789','abc','value');
SQL
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
"$RUN" ads:products list
"$RUN" ads:holiday list diwali | grep B123456789
"$RUN" ads:pin list 31 | grep B123456789
"$RUN" ads:pin titles --export pending.json --locale fr | grep '1 exported'
grep a9993e364706816aba3e25717850c26c9cd0d89d pending.json
echo '[{"pinAdId":1,"holidayAdId":2,"locale":"fr","sourceHash":"a9993e364706816aba3e25717850c26c9cd0d89d","title":"Sac"},{"pinAdId":1,"holidayAdId":2,"locale":"ja","sourceHash":"outdated","title":"かばん"}]' >ad.json
"$RUN" ads:pin titles --apply ad.json | grep '1 saved'
"$RUN" ads:holiday titles --apply ad.json | grep '1 saved'
"$RUN" ads:pin titles --export after.json --locale fr | grep '0 exported'
"$RUN" ads:holiday titles --export after-holiday.json --locale fr | grep '0 exported'
"$RUN" ads:holiday remove diwali b123456789 | grep true
"$RUN" ads:holiday remove diwali b123456789 | grep false
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "HolidayAdTranslation"')" = 0 ]
[ "$(sql -c 'SELECT title FROM "PinAdTranslation"')" = Sac ]
sql <<'SQL'
UPDATE "Pin" SET title='Updated',description='Source sentence.' WHERE id=31;
SQL
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
"$RUN" translations:sync --pin 31 --locale fr --dry-run | grep '1 pins to translate'
"$RUN" translations:sync --pin 31 --locale fr --export pt.json
source_hash=$(sed -n 's/.*"sourceHash":"\([0-9a-f]*\)".*/\1/p' pt.json)
test "$(echo -n "$source_hash" |wc -c)" -eq 40
echo "[{\"pinId\":31,\"locale\":\"fr\",\"sourceHash\":\"$source_hash\",\"title\":\"Titre\",\"description\":\"Une phrase.\"},{\"pinId\":31,\"locale\":\"fr\",\"sourceHash\":\"stale\",\"title\":\"Replaced\"}]" >translated.json
"$RUN" translations:sync --apply translated.json | grep '1 of 2 saved'
"$RUN" translations:sync --pin 31 --locale fr --dry-run | grep '0 pins to translate'
"$RUN" translations:sync --pin 31 --locale fr --force --dry-run | grep '1 pins to translate'
SCRIPT
sql <<'SQL'
UPDATE "Pin" SET description='New sentence.' WHERE id=31;
SQL
cli <<'SCRIPT'
cd /fixtures
"$RUN" translations:sync --pin 31 --locale fr --export pt2.json
grep -F '"changed":{"fr":["description"]}' pt2.json
source_hash=$(sed -n 's/.*"sourceHash":"\([0-9a-f]*\)".*/\1/p' pt2.json)
echo "[{\"pinId\":31,\"locale\":\"fr\",\"sourceHash\":\"$source_hash\",\"description\":\"Nouvelle phrase.\"}]" >translated2.json
"$RUN" translations:sync --apply translated2.json | grep '1 of 1 saved'
SCRIPT
[ "$(sql -c 'SELECT title,description FROM "PinTranslation" WHERE "pinId"=31')" = 'Titre|Nouvelle phrase.' ]
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
"$RUN" traders:seed --dry-run | grep '"validated":29'
"$RUN" traders:seed | grep '"added":29'
"$RUN" traders:seed | grep '"skipped":29'
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "TraderPosition" WHERE "entryPrice" IS NOT NULL')" = 5 ]
sql <<'SQL'
UPDATE "Company" SET "tickerSymbol"='GD',description='Demo description',"wikiUrl"='https://example.org/wiki' WHERE id=9;
UPDATE "PersonTrade" SET ticker='GD',sector='defense' WHERE "personId"=55555;
INSERT INTO "PersonCommittee" ("personId","committeeId",name,chamber,sectors,"sourceUrl") VALUES(55555,'HSAS','Armed Services','house',ARRAY['defense'],'https://example.org/committee');
SQL
cli <<'SCRIPT'
"$RUN" companies:wiki --id 9 --dry-run | grep '1 company wikis checked'
"$RUN" companies:wiki --id 9 | grep '1 company wikis built'
"$RUN" gov:wiki
"$RUN" gov:wiki --filings | grep '1 filing wikis built'
SCRIPT
sql <<'SQL'
DO $$
BEGIN
IF NOT EXISTS(SELECT 1 FROM "CompanyWiki" WHERE "companyId"=9 AND page LIKE '%Armed Services%' AND page LIKE '%defense%') THEN RAISE EXCEPTION 'Missing oversight'; END IF;
IF NOT EXISTS(SELECT 1 FROM "GovWiki" WHERE kind='filing' AND page LIKE '%possible-conflict%') THEN RAISE EXCEPTION 'Missing filing conflict'; END IF;
IF NOT EXISTS(SELECT 1 FROM "GovWiki" WHERE kind='committee' AND key='HSAS' AND page LIKE '%GD (1)%') THEN RAISE EXCEPTION 'Missing committee trade'; END IF;
END $$;
SQL
sql <<'SQL'
UPDATE "Person" SET "bioguideId"='D123456' WHERE id=55555;
INSERT INTO "CommitteeSector" ("committeeId",sectors) VALUES('HSAS02',ARRAY['healthcare']);
SQL
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
mkdir /fixtures/committees
cd /fixtures/committees
echo '[{"thomas_id":"HSAS","name":"Armed Services","type":"house","subcommittees":[{"thomas_id":"02","name":"Energy"}]}]' >committees-current.json
echo '{"HSAS":[{"bioguide":"D123456","name":"Demo","rank":1}],"HSAS02":[{"bioguide":"D123456","name":"Demo","rank":2}]}' >committee-membership-current.json
echo '{"0":{"ticker":"GD","cik_str":123}}' >company_tickers.json
echo '{"sic":"3725","sicDescription":"Aircraft parts"}' >CIK0000000123.json
"$RUN" people:committees --dir . --dry-run
"$RUN" people:committees --dir .
"$RUN" people:committees --dir . --sectors | grep '0 tickers processed'
echo '{}' >committee-membership-current.json
if "$RUN" people:committees --dir . --seats; then exit 1; fi
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "PersonCommittee"')" = 2 ]
[ "$(sql -c "SELECT sectors[1] FROM \"PersonCommittee\" WHERE \"committeeId\"='HSAS02'")" = healthcare ]
[ "$(sql -c "SELECT sector FROM \"TickerSector\" WHERE ticker='GD'")" = defense ]
[ "$(sql -c 'SELECT sector FROM "PersonTrade" WHERE "personId"=55555')" = defense ]
cli <<'SCRIPT'
cd /fixtures
echo '[{"name":"Demo","matter":{"status":"charged","sourceUrl":"https://example.org/one","title":"Statement from official","summary":"Fixture charge"}},{"name":"Demo","matter":{"status":"open"}},{"name":"NoMatchForFixture","matter":{"status":"open"}}]' >doj.json
"$RUN" people:sweep --out results --date 2026-12-01 doj.json | grep '1 people matched, 1 with matters, 1 unmatched names'
grep 'Fixture charge' results/sweep-matters.json
grep 'blocked' results/sweep-notes.json
grep 'NoMatchForFixture' results/sweep-unmatched.json
grep '"open": 1' results/sweep-people.json
"$RUN" people:notes results/sweep-notes.json --dry-run
SCRIPT
sql <<'SQL'
INSERT INTO "User" ("userName","firstName","lastName") VALUES ('@TravelDesk','Travel','Desk');
SQL
cli <<'SCRIPT'
"$RUN" activities:seed --cities austin --dry-run | grep 'pins would be added'
"$RUN" activities:seed --cities austin | grep 'pins added'
"$RUN" activities:seed --cities austin | grep '^0 pins added, .* linked, 0 photos attached'
"$RUN" db:check-pin-cache
SCRIPT
sql <<'SQL'
DO $$
BEGIN
IF NOT EXISTS (SELECT 1 FROM "Pin" p JOIN "User" u ON u.id=p."userId" JOIN "PinReference" r ON r."pinId"=p.id JOIN "PinTag" t ON t."pinId"=p.id JOIN "PinMedium" m ON m."pinId"=p.id WHERE u."userName"='@TravelDesk' AND p.location IS NOT NULL AND t.name='Seasonal' AND r.confidence=85) THEN RAISE EXCEPTION 'Missing activity evidence'; END IF;
END $$;
SQL
sql <<'SQL'
INSERT INTO "PinView" ("pinId",viewer) VALUES(31,'u:20') ON CONFLICT DO NOTHING;
SQL
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
"$RUN" user-wiki:build --user 20 --out /fixtures/private-wiki | grep '1 user wikis built'
test -s /fixtures/private-wiki/users/20-partner.md
grep '/pin/31/updated' /fixtures/private-wiki/users/20-partner.md
"$RUN" restaurants:seed --user-id 20 --regions san-diego --dry-run >/fixtures/dining.json
grep -q '"dryRun":true' /fixtures/dining.json
"$RUN" restaurants:specials:seed --dry-run
"$RUN" restaurants:specials:seed
"$RUN" restaurants:specials:seed | grep '0 inserted'
"$RUN" restaurants:special-pins --region san-diego >/fixtures/missing
grep 'require reviewed' /fixtures/missing
SCRIPT
[ "$(sql -c 'SELECT profile->'\''clicked'\''->>0 FROM "UserWiki" WHERE "userId"=20')" = 31 ]
cli <<'SCRIPT'
cat >/fixtures/company.json <<'JSON'
{"9":{"marketCap":{"data":{"summaryData":{"MarketCap":{"value":"$20,001,511"}}}},"wiki":{"title":"Demo","extract":"Demo makes things. Some sell. Third sentence."},"entity":{"claims":{"P856":[{"mainsnak":{"datavalue":{"value":"https://www.example.org"}}}]},"labels":{"zh":{"value":"测试公司"}}}}}
JSON
for what in marketcap describe logos local-names; do
 "$RUN" companies:$what --id 9 --all --dry-run | grep '1 companies selected'
 "$RUN" companies:$what --id 9 --all --file /fixtures/company.json | grep '1 companies checked'
 "$RUN" companies:$what --id 9 --dry-run | grep '0 companies selected'
done
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 IF NOT EXISTS(SELECT 1 FROM "Company" WHERE id=9 AND "marketCap"=20001511 AND "logoUrl" LIKE 'https://www.google.com/s2/favicons?domain=%' AND cardinality("localNames")=2 AND description='Demo makes things. Some sell.') THEN RAISE EXCEPTION 'Company import mismatch'; END IF;
END $$;
SQL
sql <<'SQL'
INSERT INTO "Source"(id,"urlKey",url,kind,text) VALUES (1729,'slug.test','https://slug.test','web','Source import fixture text');
INSERT INTO "PinSource"("pinId","sourceId",role) VALUES(31,1729,'reference');
SQL
cli <<'SCRIPT'
"$RUN" wiki:export --out /fixtures/source-review --pin 31
cd /fixtures/source-review
grep 'Source import fixture text' wikis/1729.json
cat >results/wikis/1729.json <<'JSON'
{"title":"Page title","summary":"Short summary","body":"Page body","tags":["TEST","test"],"lastModified":"2026-05-01","topics":[{"title":"Topic title","summary":"Short topic","body":"Topic body","tags":["item"]}]}
JSON
"$RUN" wiki:apply --dir . --dry-run | grep '1 source pages validated'
"$RUN" wiki:apply --dir . --by process:fixture | grep '1 source pages saved'
"$RUN" wiki:apply --dir . | grep '0 source pages saved'
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "SourceWiki" WHERE "sourceId"=1729')" = 2 ]
[ "$(sql -c 'SELECT "generatedBy" FROM "Source" WHERE id=1729')" = 'process:fixture' ]
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
mkdir photodir
cd photodir
echo 'iVBORw0KGgoAAAANSUhEUgAAAyAAAAHCAQAAAAA/GJBlAAAAQ0lEQVR42u3BgQAAAADDoPlTX+EAVQEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAvAaxigABpGVuEAAAAABJRU5ErkJggg==' | base64 -d >photo.png
echo '[{"citySlug":"austin","slug":"demo"}]' >activities.json
echo '[{"key":"austin/demo","imageUrl":"https://images.example.org/raw","pageUrl":"https://example.org/events","credit":"Example credit","file":"photo.png"}]' >input.json
"$RUN" activities:photos:import --catalog . --dir . --prefix https://images.example.org/thumb/ input.json --dry-run | grep '1 photos validated'
test ! -e activityPhotos.json
echo busy >activityPhotos.json.part
if "$RUN" activities:photos:import --catalog . --dir . --prefix https://images.example.org/thumb/ input.json; then exit 1;fi
test ! -e activity-images
grep busy activityPhotos.json.part
rm activityPhotos.json.part
"$RUN" activities:photos:import --catalog . --dir . --prefix https://images.example.org/thumb/ input.json | grep '1 photos recorded'
grep 'https://images.example.org/thumb/activity-images/austin/demo-' activityPhotos.json
test -s activity-images/austin/demo-*.webp
"$RUN" activities:photos --catalog . --dir . | grep '0 photos recorded'
test ! -e activityPhotos.json.part
SCRIPT
sql <<'SQL'
INSERT INTO "Pin"(id,"userId",title,"dateConfidence","allDay","utcStartDateTime","sourceUrl")
SELECT seq,(SELECT "userId" FROM "Pin" WHERE id=31),'Fixture season '||seq,'scheduled',true,('2026-02-01'::date+(seq-2000))::timestamp,'https://myanimelist.net/anime/'||seq
FROM generate_series(2001,2003) seq;
UPDATE "Pin" SET "parentId"=2001 WHERE id=2003;
SQL
cli <<'SCRIPT'
cd /fixtures
echo '[{"idMal":2002,"relations":{"edges":[{"relationType":"PREQUEL","node":{"type":"ANIME","idMal":2001}}]}},{"idMal":2003,"relations":{"edges":[{"relationType":"PREQUEL","node":{"type":"ANIME","idMal":2002}}]}}]' >anime.json
"$RUN" threads:prequels --file anime.json | grep 'Would thread 2 pins'
"$RUN" threads:prequels --file anime.json --apply | grep 'Threaded 2 pins'
"$RUN" threads:prequels --file anime.json | grep 'Would thread 0 pins'
echo '[{"id":{"bioguide":"SEAT12"}}]' >legislators-current.json
echo '[{"name":{"first":"Demo","last":"Rep"},"id":{"bioguide":"SEAT11"},"terms":[{"type":"rep","state":"TX","district":11,"start":"2015-01-01","end":"2017-01-02","party":"Democrat"}]}]' >legislators-historical.json
"$RUN" people:terms --dir . | grep '1 changes'
"$RUN" people:terms --dir . --apply | grep '1 changes'
"$RUN" people:terms --dir . --apply | grep '0 changes'
echo '{"MrBeast":{"search":[{"description":"test content creator","id":"Q91827","label":"Demo Creator"}],"entities":{"Q91827":{"sitelinks":{"enwiki":{"title":"Demo Creator"}}}}}}' >creator.json
"$RUN" people:netizens --file creator.json --save | grep '1 creators matched'
SCRIPT
[ "$(sql -c 'SELECT role FROM "Person" WHERE slug=$$demo-creator$$')" = netizen ]
cli <<'SCRIPT'
cd /fixtures/photodir
echo '{"demo-creator":{"file":"photo.png","credit":"Fixture credit"}}' >avatars.json
"$RUN" people:netizen-avatars --file avatars.json --dir . --prefix https://images.example.org/thumb --save | grep '1 avatars verified'
test -s people/demo-creator-*.png
SCRIPT
[ "$(sql -c 'SELECT "photoCredit" FROM "Person" WHERE slug=$$demo-creator$$')" = 'Fixture credit' ]
sql <<'SQL'
INSERT INTO "Pin"(id,"userId","companyId",title,"dateConfidence","allDay","utcStartDateTime","sourceUrl") SELECT n,(SELECT "userId" FROM "Pin" WHERE id=31),9,t,'estimated',true,'2026-02-01'::date+(n-3000),'https://test.example/'||n FROM (VALUES(3001,'Fixture Orbital Launch'),(3002,'Will Fixture Orbital Launch happen?')) s(n,t);
INSERT INTO "PinTag"("pinId",name,kind,source) VALUES(3002,'Predicted','topic','user');
SQL
cli <<'SCRIPT'
cd /fixtures
"$RUN" threads:predicted --ids 3002 | grep '1 predicted pins would change'
"$RUN" threads:predicted --ids 3002 --apply | grep '1 predicted pins threaded'
"$RUN" companies:sentiment --export tones.json
grep 'Fixture Orbital Launch' tones.json
"$RUN" comments:sentiment --dry-run
"$RUN" reviews:sentiment --dry-run
echo '[{"id":3002,"sentiment":0.6,"textHash":"stale"}]' >stale.json
"$RUN" companies:sentiment --apply stale.json | grep '"skipped":1'
SCRIPT
[ "$(sql -c 'SELECT "parentId" FROM "Pin" WHERE id=3002')" = 3001 ]
cli <<'SCRIPT'
cd /fixtures
echo '[{"pinId":3001,"aroma":1,"bitterness":2,"sweetness":2,"astringency":1,"umami":0,"pungent":1,"coolness":3,"abv":5}]' >taste.json
"$RUN" products:taste --file taste.json --out posts.json | grep '1 valid, 0 saved'
"$RUN" products:taste --file taste.json --apply | grep '1 valid, 1 saved'
echo '[{"pinId":3001,"scores":{"range":4,"charging":null,"acceleration":3.5,"assistance":1,"space":3,"value":2}}]' >car.json
"$RUN" products:carperf --file car.json --dry | grep '1 valid, 0 saved'
"$RUN" products:carperf --file car.json | grep '1 valid, 1 saved'
echo '[{"pinId":3001,"scores":{"food":4,"service":3.5,"ambience":4,"value":null,"acclaim":5},"sources":[{"url":"https://dining.example.org/page","title":"Dining","text":"A review","wiki":{"title":"Dining","summary":"Reviewed","body":"Review details","tags":["dining"]}}]}]' >dining.json
"$RUN" restaurants:dining --file dining.json | grep '1 valid, 1 saved'
"$RUN" restaurants:dining --file dining.json | grep '1 valid, 1 saved'
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "SourceWiki" w JOIN "PinSource" p ON w."sourceId"=p."sourceId" WHERE p."pinId"=3001 AND w.title=$$Dining$$')" = 1 ]
sql -c 'UPDATE "PinTaste" SET source=$$hand$$ WHERE "pinId"=3001'
cli <<'SCRIPT'
"$RUN" products:taste --file /fixtures/taste.json --apply | grep '1 valid, 0 saved, 1 manual'
SCRIPT
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
"$RUN" companies:parents --set 'Test=Test Holding' | grep '1 companies updated'
if "$RUN" companies:parents --set 'Test Holding=Test'; then exit 1; fi
echo '[{"company":"Test","executives":[{"name":"Demo Exec","title":"CEO","salary":20000,"totalCompensation":50000,"fiscalYear":2025,"sourceUrl":"https://example.org/proxy"}]}]' >executives.json
"$RUN" companies:executives --apply executives.json | grep '1 companies updated'
"$RUN" industry:ornn-row --dir /repo/scripts/industry --out ornn-only.json | grep '1 requests planned'
grep 'ornn-gpu-rental-price' ornn-only.json
"$RUN" industry:forecasts:prod --dir /repo/scripts/industry --out industry-plan.json | grep 'requests planned'
echo '{"pins":{"https://test.example/3001":[{"id":88}]}}' >remote.json
"$RUN" restaurants:dining:prod --file dining.json --cache remote.json --out dining-plan.json | grep '3 requests planned'
grep '/api/pins/88/dining' dining-plan.json
"$RUN" wiki:sync --pin 31 --dry-run
"$RUN" wiki:refetch-blocked
"$RUN" wiki:recover-dead
"$RUN" wiki:transcripts --dry-run
"$RUN" okf:export --pin 31 --out /fixtures/okf-sample
"$RUN" okf:lint --dir /fixtures/okf-sample
"$RUN" references:podcasts --id 31 --dry-run
"$RUN" stocks:sync --pin 31 --dry-run
"$RUN" markets:volume --ids 31
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "CompanyExecutive" WHERE "companyId"=9 AND name=$$Demo Exec$$')" = 1 ]
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
echo '{"objects":[{"role_type":"senator","state":"ME","party":"Independent","person":{"firstname":"Jane","lastname":"Example","bioguideid":"E000991","link":"https://govtrack.us/x/900001"}}]}' >roles.json
"$RUN" people:import --congress --file roles.json
echo '[{"bioguideId":"E000991","chamber":"senate","filingId":"nil-min","sourceUrl":"https://example.org/report","filedDate":"2026-10-02","trades":[{"txDate":"2026-10-01","asset":"Example","txType":"purchase"},{"txDate":"2026-10-01","asset":"Example","txType":"purchase"}]}]' >disclosure.json
"$RUN" people:trades --file disclosure.json --dry-run
"$RUN" people:trades --file disclosure.json | grep '"added":1'
"$RUN" people:trades --file disclosure.json | grep '"added":0'
mkdir -p fec/2024
cat >fec/2024/weball24.txt <<'DATA'
S0ME0001|EXAMPLE, JANE|I||IND|235000||400|||440|200|||||232|440|ME|||||W|62.5|120|50|12/31/2024
S0ME0002|OTHER, ALEX|C||REP|20000||700|||400|200|||||232|440|ME|||||L|37.5|120|50|12/31/2024
DATA
echo 'C001|Demo Committee' >fec/2024/cm.txt
echo 'C001|||||24K|||||||||850||S0ME0001' >fec/2024/itpas2.txt
"$RUN" people:campaigns --dir fec --cycles 2024
echo '[{"companyId":9,"product":"Widget","pictureUrl":"https://test.example/p.jpg"}]' >pic.json
"$RUN" products:pictures --apply pic.json
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "PersonTrade" WHERE "filingId"=$$nil-min$$')" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "PersonCampaignRival" WHERE "fecCandidateId"=$$S0ME0002$$')" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "PersonCampaignPac" WHERE "committeeId"=$$C001$$ AND amount=850')" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "ProductPicture" WHERE "companyId"=9 AND product=$$Widget$$ AND source=$$hand$$')" = 1 ]
sql <<'SQL'
INSERT INTO "JobRun" (id,"jobId",slot,trigger,status) VALUES (901,'news','senate','manual','running');
INSERT INTO "AppSetting" (key,value,"utcUpdatedDateTime") VALUES ('personCampaignsRun','"2099-01-31"',now()) ON CONFLICT(key) DO UPDATE SET value=excluded.value;
SQL
cli <<'SCRIPT'
cd /fixtures
cat >senate.json <<'DATA'
[{"first":"Jane","last":"Example","filed":"11/08/2025","href":"/search/view/ptr/senate-export/","html":"<table><tr><td>1</td><td>10/24/2025</td><td>Self</td><td>XYZ</td><td>Example</td><td>Stock</td><td>Sale</td><td>$1,001 - $15,000</td></tr></table>"}]
DATA
CHRONOPIN_OFFLINE=1 CHRONOPIN_SENATE_FILE=senate.json "$RUN" jobs:mcp --run 901 >senate-replies <<'RPC'
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"person_campaigns_update","arguments":{}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"person_trades_update","arguments":{}}}
RPC
if grep '"isError":true' senate-replies; then exit 1;fi
grep 'due.*false' senate-replies
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "PersonTrade" WHERE "filingId"=$$senate-export$$ AND "amountHigh"=15000')" = 1 ]
[ "$(sql -c 'SELECT jsonb_array_length(actions) FROM "JobRun" WHERE id=901')" = 1 ]
# Share only the disposable database's loopback network. pg_dump and pg_restore
# are supplied by the same Postgres image used by the server.
docker run --rm -i --network "container:$db" -v "$binary" \
    -v "$PWD/scripts/db/schema:/repo/scripts/db/schema:ro" \
    -v "$PWD/src/server/data:/repo/src/server/data:ro" \
    -v "$name:/fixtures" -w /repo -e "JOBS_REAL_BINARY=$exe" -e RUN=/fixtures/test-jobs \
    --entrypoint sh chronopin-postgis:17 -eu <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
export DATABASE_URL=postgres://postgres@127.0.0.1/test
"$RUN" db:dump-local --target test --file /fixtures/check.dump
test "$(stat -c %a /fixtures/check.dump)" = 600
if "$RUN" db:dump-local --target test --file /fixtures/check.dump; then exit 1; fi
if "$RUN" db:pull-prod --target other --file /fixtures/check.dump --yes; then exit 1; fi
export DATABASE_URL=postgres://postgres@127.0.0.1/local_copy
createdb -h 127.0.0.1 -U postgres local_copy
psql "$DATABASE_URL" -c 'CREATE TABLE sentinel(id int)'
"$RUN" db:pull-prod --target local_copy --file /fixtures/check.dump | grep 'Pass --yes'
pg_dump -Fc -h 127.0.0.1 -U postgres -t 'public."PersonTrade"' test >/fixtures/invalid.dump
if "$RUN" db:pull-prod --target local_copy --file /fixtures/invalid.dump --yes; then exit 1; fi
psql "$DATABASE_URL" -c 'SELECT * FROM sentinel'
"$RUN" db:pull-prod --target local_copy --file /fixtures/check.dump --yes
test -s /fixtures/check.dump
test "$(psql "$DATABASE_URL" -Atc 'SELECT count(*) FROM "PersonTrade" WHERE "filingId"=$$nil-min$$')" = 1
test "$(psql "$DATABASE_URL" -Atc "SELECT count(*) FROM pg_database WHERE datname ~ '^cp_(in|old)_'")" = 0
SCRIPT
. native/jobs/test-music.sh
. native/jobs/test-people.sh
# Offline diagnostics compare a saved public response with this isolated job.
sql <<'SQL'
INSERT INTO "Company"(id,name) VALUES (350004,'Draft fixture');
INSERT INTO "Pin"(id,"companyId","userId",title,"productName","utcStartDateTime")
 VALUES (350004,350004,17,'GPT-5','Thinking','2026-10-19');
INSERT INTO "JobRun" (id,"jobId",slot,trigger,status,tasks,"utcStartedDateTime","utcFinishedDateTime")
 VALUES (99401,'news','outlook-fixture','manual','ok','["stockOutlook"]','2026-10-19T12:00Z','2026-10-19T12:30Z');
INSERT INTO "StockOutlook" (side,symbol,"weekOf",rationale,"utcGeneratedDateTime") VALUES
 ('bullish','AAA','2026-10-19','a','2026-10-19T12:10Z'),('bearish','BBB','2026-10-19','b','2026-10-19T12:10Z')
 ON CONFLICT (side) DO UPDATE SET symbol=excluded.symbol,"weekOf"=excluded."weekOf",rationale=excluded.rationale,"utcGeneratedDateTime"=excluded."utcGeneratedDateTime";
INSERT INTO "StockWeekForecast" (symbol,"weekOf","predictedPct","latestPredictedPct",reason,"utcGeneratedDateTime")
 VALUES ('AAA','2026-10-19',1,2,'a','2026-10-19T12:20Z'),('BBB','2026-10-19',-1,NULL,'b','2026-10-19T12:20Z');
SQL
before=$(sql -c 'SELECT coalesce(sum(count),0) FROM "AdImpression"')
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
echo '{"Z-series":["thinking"],"Anything":["GPT"]}' > diagnostics-rules.json
"$RUN" company:hub-draft 'Draft fixture' diagnostics-rules.json | grep 'Z-series'
"$RUN" ads:audit-relevance | grep 'pinsChecked'
cat >outlook.json <<'JSON'
{"picks":[
 {"side":"bullish","symbol":"AAA","weekOf":"2026-10-19","rationale":"a","generatedAt":"2026-10-19T12:10:00Z","week":{"predicted":1,"latestPredicted":2,"updatedAt":"2026-10-19T12:20:00Z"}},
 {"side":"bearish","symbol":"BBB","weekOf":"2026-10-19","rationale":"b","generatedAt":"2026-10-19T12:10:00Z","week":{"predicted":-1,"updatedAt":"2026-10-19T12:20:00Z"}}]}
JSON
"$RUN" jobs:check-outlook 99401 outlook.json | grep 'AAA'
sed 's/12:20:00/12:45:00/g' outlook.json >stale-outlook.json
if "$RUN" jobs:check-outlook 99401 stale-outlook.json; then exit 1; fi
SCRIPT
[ "$before" = "$(sql -c 'SELECT coalesce(sum(count),0) FROM "AdImpression"')" ]
. native/jobs/test-corporate.sh
. native/jobs/test-market-photos.sh
. native/jobs/test-company-data.sh
. native/jobs/test-ads.sh
. native/jobs/test-daily.sh
. native/jobs/test-commands.sh
. native/jobs/test-hospitality.sh
. native/jobs/test-geodata.sh
. native/jobs/test-power.sh
. native/jobs/test-imports.sh
. native/jobs/test-disclosures.sh
. native/jobs/test-executive.sh
echo 'Rust job integration checks passed'
record_results
