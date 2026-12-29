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
    exe=/build/target/release/jobs
fi
cleanup(){
    docker rm -f "$db" >/dev/null 2>&1 || :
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
cli(){
    docker run --rm -i --network "$name" -v "$binary" \
      -v "$PWD/scripts/db/schema:/repo/scripts/db/schema:ro" \
      -v "$PWD/src/server/data:/repo/src/server/data:ro" \
      -v "$name:/fixtures" -w /repo -e "DATABASE_URL=postgres://postgres@$db/test" \
      -e SESSION_SECRET=test-secret-never-deployed -e "RUN=$exe" alpine sh -eu
}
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
echo '[{"id":9,"name":"Test"}]' >seedCompanies.json
echo '[{"id":31,"companyId":9,"title":"Old","user":{"id":17},"utcStartDateTime":"-002560-01-01T00:00:00.000Z","latitude":29.9,"longitude":31.1,"media":[{"id":52,"type":"3"}],"references":[{"id":53,"url":"https://example.org","confidence":80}]}]' >seedPins.json
echo '[{"id":2,"pinId":31,"name":"Demo","kind":"topic","source":"user"}]' >seedTags.json
"$RUN" create:data --only public --dir /fixtures
if "$RUN" create:data --only public --dir /fixtures; then exit 1;fi
"$RUN" db:check-pin-cache
echo '[{"pinId":31,"locale":"fr","title":"Ancien","sourceHash":"0123456789abcdef0123456789abcdef01234567"}]' >seedTranslations.json
"$RUN" create:data --only translations --dir /fixtures
"$RUN" backup:data --only translations --dir /fixtures/saved
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "User" WHERE id=17 AND password IS NULL')" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "Pin" p JOIN "PinMedium" m ON m."pinId"=p.id WHERE p.id=31 AND m."mediumId"=52 AND ST_Y(p.location::geometry)=29.9 AND extract(year from p."utcStartDateTime")=-2561')" = 1 ]
sql -c 'DELETE FROM "PinTranslation"'
cli <<'SCRIPT'
"$RUN" create:data --only translations --dir /fixtures/saved
SCRIPT
[ "$(sql -c 'SELECT title FROM "PinTranslation"')" = Ancien ]
echo 'Rust job integration checks passed'
