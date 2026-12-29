#!/bin/sh
# Run the built image on an isolated network with no host ports or secrets.
set -eu
cd "$(dirname "$0")/../.."
name="chronopin-image-$$"
image=$(docker image inspect -f '{{.Id}}' "${CHRONOPIN_IMAGE:-chronopin-native:local}")
printf 'Testing %s\n' "$image"
docker run --network none --rm "$image" sh -ec '
  test "$(id -u)" -ne 0
  for tool in chronopin /usr/local/bin/jobs pg_dump pg_restore; do command -v "$tool"; done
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
docker run -d --name "$name-db" --network "$name" -e POSTGRES_PASSWORD -e POSTGRES_DB=chronopin chronopin-postgis:17 >/dev/null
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
    docker network create "$name-browser" >/dev/null
    set -- --network "$name-browser" -p 127.0.0.1::3080
fi
docker run -d "$@" --name "$name-web" --network "$name" -e DATABASE_URL -e SESSION_SECRET \
    -e REDIS_URL="redis://$name-redis:6379" -e CHRONOPIN_OFFLINE=1 \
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
echo 'Runtime image passed'
if [ "${RUN_BROWSER_BENCH:-0}" = 1 ]; then
    docker exec -i "$name-db" psql -X -v ON_ERROR_STOP=1 -U postgres -d chronopin <<'SQL'
INSERT INTO "User"(id,"userName","firstName","lastName",email)
VALUES(990001,'@sample','Sample','Publisher','sample@example.invalid');
INSERT INTO "Pin"("userId",title,"dateConfidence","allDay","utcStartDateTime")
SELECT 990001, 'Timeline fixture ' || i, 'scheduled', false,
       date_trunc('day',now()) + i * interval '6 hours'
FROM generate_series(-100,650) AS i;
SQL
    docker exec "$name-redis" redis-cli FLUSHDB >/dev/null
    port=$(docker port "$name-web" 3080/tcp | sed -n 's/^127\.0\.0\.1://p')
    test -n "$port"
    CHRONOPIN_BENCH_PORTS="$port" cargo test --locked --manifest-path native/Cargo.toml --test browser -- --ignored --nocapture
fi
