#!/bin/sh
# Smoke stays internal. Browser mode also publishes ephemeral loopback ports.
set -eu
cd "$(dirname "$0")/../.."
name="chronopin-image-$$"
image=$(docker image inspect -f '{{.Id}}' "${CHRONOPIN_IMAGE:-chronopin-native:local}")
printf 'Testing %s\n' "$image"
docker run --network none --rm "$image" sh -ec '
  test "$(id -u)" -ne 0
  for tool in chronopin /usr/local/bin/jobs pg_dump pg_restore pdftotext; do command -v "$tool"; done
  for tool in node nodejs npm npx pnpm yarn; do
    if command -v "$tool"; then exit 1; fi
  done
  /usr/local/bin/jobs --help | grep -q "products:review-dates"
'
cleanup() {
    docker rm -fv "$name-web" "$name-db" "$name-redis" >/dev/null 2>&1 || :
    docker network rm "$name" "$name-browser" >/dev/null 2>&1 || :
}
docker network create --internal "$name" >/dev/null
trap cleanup EXIT
trap 'exit 1' INT TERM
POSTGRES_PASSWORD=$(openssl rand -hex 24)
SESSION_SECRET=$(openssl rand -hex 32)
DATABASE_URL="postgres://postgres:$POSTGRES_PASSWORD@$name-db/chronopin"
export POSTGRES_PASSWORD SESSION_SECRET DATABASE_URL
set --
if [ "${RUN_BROWSER_BENCH:-0}" = 1 ]; then
    docker network create "$name-browser" >/dev/null
    set -- --network "$name-browser" -p 127.0.0.1::5432
fi
docker run -d "$@" --name "$name-db" --network "$name" --tmpfs /var/lib/postgresql/data:size=512m \
    -e POSTGRES_PASSWORD -e POSTGRES_DB=chronopin chronopin-postgis:17 >/dev/null
docker run -d --name "$name-redis" --network "$name" redis:7-alpine redis-server --save '' --appendonly no >/dev/null
i=0
until docker exec "$name-db" pg_isready -h 127.0.0.1 -U postgres -d chronopin >/dev/null; do
    i=$((i+1))
    [ "$i" -lt 75 ] || exit 1
    sleep 1
done
docker run --rm --network "$name" -e DATABASE_URL "$image" jobs create:db
set --
if [ "${RUN_BROWSER_BENCH:-0}" = 1 ]; then
    # Keep layout and media writes out of the timeline benchmark.
    docker exec "$name-db" createdb -U postgres -T chronopin chronopin_browser
    set -- --network "$name-browser" -p 127.0.0.1::3080
fi
docker run -d "$@" --name "$name-web" --network "$name" -e DATABASE_URL -e SESSION_SECRET \
    -e CHRONOPIN_SLOT=primary -e REDIS_URL="redis://$name-redis:6379" -e CHRONOPIN_OFFLINE=1 -e CHRONOPIN_LOCAL_MAIL=1 \
    -e SITE_URL=http://127.0.0.1:3080 "$image" >/dev/null
i=0
until docker exec "$name-web" wget -q -O /dev/null http://127.0.0.1:3080/health; do
    i=$((i+1))
    [ "$i" -lt 45 ] || exit 1
    sleep 1
done
docker exec "$name-web" sh -ec '
    url=http://127.0.0.1:3080
    wget -qO- "$url/api/main" | grep -q "\"queryCount\":0"
    wget -qO /dev/null "$url/"
    wget -S -O /dev/null "$url/" 2>&1 | grep -i "x-home-cache: HIT"
    wget -qO /tmp/login "$url/login"
    if grep -q "/auth/apple" /tmp/login; then
        echo "Apple login exposed without credentials" >&2
        exit 1
    fi
'
# Verify an actual signup without a mail provider. Never echo the one-time link.
docker exec "$name-web" wget -qO /dev/null --header='Content-Type: application/json' \
    --post-data='{"email":"local-check@example.invalid","password":"fixture-only","userName":"@localcheck","firstName":"Local","lastName":"Check","birthday":"2004-02-29","phone":"+1 456 789 0123"}' \
    http://127.0.0.1:3080/api/users
i=0
while :; do
    link=$(docker logs "$name-web" 2>&1 | sed -n 's|^Local verification link for account [0-9]* \(http://127\.0\.0\.1:3080/auth/verify-email?token=[A-Za-z0-9._-]*\)$|\1|p' | tail -1)
    [ -z "$link" ] || break
    i=$((i+1))
    [ "$i" -lt 15 ] || exit 1
    sleep 1
done
docker exec "$name-web" wget -qO /dev/null "$link"
unset link
verified=$(docker exec -i "$name-db" psql -X -v ON_ERROR_STOP=1 -At -U postgres -d chronopin <<'SQL'
SELECT count(*) FROM "User" WHERE email='local-check@example.invalid' AND "emailVerifiedDateTime" IS NOT NULL;
SQL
)
test "$verified" = 1
echo 'Local email verification passed'
echo 'Runtime image passed'
if [ "${RUN_BROWSER_BENCH:-0}" = 1 ]; then
    docker exec -i "$name-db" psql -X -v ON_ERROR_STOP=1 -U postgres -d chronopin <<'SQL'
INSERT INTO "User"(id,"userName","firstName","lastName",email)
VALUES(990001,'@sample','Sample','Publisher','sample@example.invalid');
INSERT INTO "Pin"("userId",title,"dateConfidence","allDay","utcStartDateTime")
SELECT 990001, 'Timeline fixture ' || i, 'scheduled', false,
       date_trunc('day',now()) + i * interval '6 hours'
FROM generate_series(-100,650) AS i;
-- Keep the dense day far from the benchmark range, with a full previous
-- and next page either side of noon. Vary row heights to catch grid reflow.
INSERT INTO "Pin"("userId",title,description,"dateConfidence","allDay","utcStartDateTime")
SELECT 990001, 'Dense fixture ' || i, repeat('Variable height. ', 1 + (i+60)%9),
       'scheduled', false, timestamptz '2040-06-01 12:00:00+00' + i * interval '1 minute'
FROM generate_series(-60,60) AS i;
SQL
    revision=$(docker exec "$name-web" cat /srv/revision)
    if [ -n "$revision" ]; then
        pin=$(docker exec "$name-db" psql -XAt -U postgres -d chronopin -c 'SELECT min(id) FROM "Pin"')
        nonce=$(openssl rand -hex 16)
        expected=$(printf '%s/primary/%s' "$revision" "$nonce" | openssl dgst -sha256 | awk '{print $NF}')
        docker exec "$name-web" wget -S -O /dev/null "http://127.0.0.1:3080/api/pins/$pin?rollout_check=$nonce" 2>&1 \
            | grep -iq "x-chronopin-release: $expected"
        echo 'Release identity challenge passed'
    fi
    docker exec "$name-redis" redis-cli FLUSHDB >/dev/null
    port=$(docker port "$name-web" 3080/tcp | sed -n 's/^127\.0\.0\.1://p')
    test -n "$port"
    db_port=$(docker port "$name-db" 5432/tcp | sed -n 's/^127\.0\.0\.1://p')
    test -n "$db_port"
    fixture_password=$(openssl rand -hex 24)
    CHRONOPIN_BROWSER_DB_PORT="$db_port" CHRONOPIN_BROWSER_DB_PASSWORD="$POSTGRES_PASSWORD" \
        CHRONOPIN_FIXTURE_PASSWORD="$fixture_password" CHRONOPIN_DENSE_DAY=1 CHRONOPIN_BENCH_PORTS="$port" \
        cargo test --locked --manifest-path native/Cargo.toml --test browser -- --include-ignored --nocapture --test-threads=1
fi
