#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
image=$(docker image inspect -f '{{.Id}}' "${CHRONOPIN_IMAGE:-chronopin-native:local}")
name=cp-mixed-$$
cleanup(){
    docker rm -fv "$name-db" "$name-web" "$name-redis" "$name-client" >/dev/null 2>&1 || :
    docker network rm "$name" >/dev/null 2>&1 || :
    docker volume rm "$name" >/dev/null 2>&1 || :
}
docker network create --internal "$name" >/dev/null
trap cleanup EXIT
trap 'exit 1' INT TERM
docker volume create "$name" >/dev/null
echo "$image"
docker run --rm --network none -v "$PWD/native/bench:/src:ro" -v "$name:/binout" rust:1.101-alpine \
    rustc --edition=2024 -O /src/mixed.rs -o /binout/mixed
docker run -d --network "$name" --name "$name-db" --network-alias db --cpus 3 --memory 1800m \
    -e POSTGRES_DB=test -e POSTGRES_HOST_AUTH_METHOD=trust chronopin-postgis:17 \
    -c jit=off -c shared_buffers=256MB -c max_connections=64 >/dev/null
docker run -d --network "$name" --name "$name-redis" --network-alias cache redis:7-alpine \
    redis-server --save '' --appendonly no --maxmemory 96mb --maxmemory-policy allkeys-lru >/dev/null
i=0
until docker exec "$name-db" pg_isready -h 127.0.0.1 -U postgres -d test >/dev/null; do
    i=$((i+1)); [ "$i" -lt 60 ] || exit 1; sleep 1
done
DATABASE_URL=postgres://postgres@db/test
SESSION_SECRET=$(openssl rand -hex 32)
export DATABASE_URL SESSION_SECRET
if ! schema=$(docker run --rm --network "$name" -e DATABASE_URL "$image" jobs create:db 2>&1); then
    printf '%s\n' "$schema" >&2
    exit 1
fi
first=1
for size in ${POOL_SIZES:-24}; do
    echo "pool=$size"
    docker exec "$name-redis" redis-cli FLUSHDB >/dev/null
    docker run -d --network "$name" --name "$name-web" --network-alias web --cpus 2 --memory 512m \
        -e DATABASE_URL -e SESSION_SECRET -e REDIS_URL=redis://cache:6379/0 -e CHRONOPIN_OFFLINE=1 \
        -e CHRONOPIN_POOL_SIZE="$size" -e CHRONOPIN_POOL_METRICS_SECS=3 -e SITE_URL=http://web:3080 "$image" >/dev/null
    i=0
    until docker exec "$name-web" wget -qO /dev/null http://127.0.0.1:3080/health; do
        i=$((i+1)); [ "$i" -lt 30 ] || exit 1; sleep 1
    done
    if [ "$first" = 1 ]; then
        FIXTURE_TOKEN=$(docker exec "$name-web" wget -qO- --header='Content-Type: application/json' \
          --post-data='{"email":"reader@example.invalid","password":"fixture-only","userName":"@reader","firstName":"Test","lastName":"Reader","birthday":"2000-01-01","phone":"+1 456 789 0123"}' \
          http://127.0.0.1:3080/api/users | sed -n 's/^{"token":"\([^"]*\)"}$/\1/p')
        test -n "$FIXTURE_TOKEN"
        export FIXTURE_TOKEN
        docker exec -i "$name-db" psql -Xq -U postgres -d test -v ON_ERROR_STOP=1 < native/bench/mixed.sql
        first=0
    fi
    docker run --rm --name "$name-client" --network "$name" --cpus 2 --memory 256m -v "$name:/bench:ro" \
        -e FIXTURE_TOKEN -e SECONDS_PER_RUN="${SECONDS_PER_RUN:-30}" -e CLIENTS="${CLIENTS:-48}" \
        alpine /bench/mixed || { docker logs "$name-web" 2>&1 | tail -12; exit 1; }
    sleep 3
    docker logs "$name-web" 2>&1 | grep '"event":"db_pool"' || :
    docker stop "$name-web" >/dev/null
    docker rm -v "$name-web" >/dev/null
done
