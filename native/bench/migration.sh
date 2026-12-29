#!/bin/sh
# Compare an external pre-migration image with the Rust release. No published ports.
set -eu
cd "$(dirname "$0")/../.."
image_id() { docker image inspect -f '{{.Id}}' "$1"; }
before=$(image_id "${REFERENCE_IMAGE:?Set REFERENCE_IMAGE to the pre-migration standalone image}")
after=$(image_id "${CHRONOPIN_IMAGE:-chronopin-native:local}")
sidecar=$(image_id "${REFERENCE_CACHE_IMAGE:-chronopin-timeline:local}")
name=cp-migration-$(date +%s)-$$
volume=${CARGO_VOLUME:-cp-native-build}

# Compile the client separately so it is never shipped in the server image.
docker run --rm --network none -v "$PWD/native:/source:ro" -v "$volume:/build" -w /app \
    -e CARGO_HOME=/build/cargo -e CARGO_TARGET_DIR=/build/target rust:1.101-alpine sh -ec '
    cp /source/Cargo.toml /source/Cargo.lock .
    mkdir -p src/bin
    cp /source/bench/migration.rs src/bin/
    cargo build --locked --release --offline --bin migration
'
echo "next=$before rust=$after sidecar=$sidecar"
docker run --rm --network none "$before" sh -ec 'node --version; cat .next/BUILD_ID; echo'
docker run --rm --network none "$after" sh -ec 'cat /srv/revision; sha256sum /usr/local/bin/chronopin'
stop_apps() {
    docker rm -fv "$name-next" "$name-rust" >/dev/null 2>&1 || :
}
cleanup() {
    stop_apps
    docker rm -fv "$name-db" "$name-redis" "$name-cache" >/dev/null 2>&1 || :
    docker network rm "$name" >/dev/null 2>&1 || :
}
docker network create --internal "$name" >/dev/null
trap cleanup EXIT
trap 'exit 1' INT TERM

docker run -d --name "$name-db" --network "$name" --network-alias db --cpus 3 --memory 1800m \
    --tmpfs /var/lib/postgresql/data:rw,size=1024m \
    -e POSTGRES_DB=test -e POSTGRES_HOST_AUTH_METHOD=trust chronopin-postgis:17 \
    -c jit=off -c shared_buffers=256MB -c max_connections=80 -c max_locks_per_transaction=256 >/dev/null
n=0
until docker exec "$name-db" pg_isready -h 127.0.0.1 -U postgres -d test >/dev/null 2>&1; do
    n=$((n+1)); [ "$n" -lt 60 ] || exit 1; sleep 1
done
export DATABASE_URL=postgres://postgres@db/test
SESSION_SECRET=$(openssl rand -hex 32)
export SESSION_SECRET
docker run --rm --network "$name" -e DATABASE_URL "$after" jobs create:db >/dev/null
sql() { docker exec -i "$name-db" psql -XqAt -v ON_ERROR_STOP=1 -U postgres -d test "$@"; }
sql -c 'SELECT version()'
sql < native/bench/migration.sql
sql -c 'VACUUM ANALYZE'
start() {
    host=$1; shift
    docker run -d --name "$name-$host" --network "$name" --network-alias "$host" \
        --cpus 2 --memory 1024m -e DATABASE_URL -e SESSION_SECRET -e TZ=UTC "$@" >/dev/null
    n=0
    until docker exec "$name-$host" wget -qO /dev/null http://127.0.0.1:3080/api/main 2>/dev/null; do
        n=$((n+1))
        if [ "$n" -ge 40 ]; then
            echo "Readiness failed for $host" >&2
            docker logs --tail 12 "$name-$host" >&2
            exit 1
        fi
        sleep 1
    done
}
for mode in off on; do
    set --
    if [ "$mode" = on ]; then
        docker run -d --network "$name" --name "$name-redis" --network-alias redis redis:7-alpine \
            redis-server --save '' --appendonly no --maxmemory 128mb --maxmemory-policy allkeys-lru >/dev/null
        docker run -d --network "$name" --name "$name-cache" --network-alias sidecar --cpus 1 --memory 192m \
            -e REDIS_URL=redis://redis:6379/0 "$sidecar" >/dev/null
        set -- -e TIMELINE_CACHE_URL=http://sidecar:7080
    fi
    start next -e PORT=3080 -e HOSTNAME=0.0.0.0 -e NEXT_TELEMETRY_DISABLED=1 "$@" "$before"
    set --
    if [ "$mode" = on ]; then set -- -e REDIS_URL=redis://redis:6379/1; fi
    # Match the reference's canonical pagination origin. Only Docker aliases are requested.
    start rust -e BIND=0.0.0.0:3080 -e SITE_URL=https://www.chronopin.com \
        -e CHRONOPIN_OFFLINE=1 -e CHRONOPIN_POOL_SIZE=24 "$@" "$after"
    docker run --rm --network "$name" --cpus 3 -v "$volume:/build:ro" \
        alpine /build/target/release/migration "$mode"
    stop_apps
done
