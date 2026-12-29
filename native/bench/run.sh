#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
if [ -n "${CHRONOPIN_IMAGE:-}" ]; then
    image=$(docker image inspect -f '{{.Id}}' "$CHRONOPIN_IMAGE")
else
    docker volume inspect "${CARGO_VOLUME:-cp-native-build}" >/dev/null
fi
name=cp-scale-$(date +%s)-$$
db=$name-db
web=$name-web
cleanup(){
    docker rm -fv "$db" "$web" "$name-client" >/dev/null 2>&1 || :
    docker network rm "$name" >/dev/null 2>&1 || :
    docker volume rm "$name" >/dev/null 2>&1 || :
}
docker network create --internal "$name" >/dev/null
trap cleanup EXIT
trap 'exit 1' INT TERM
docker volume create "$name" >/dev/null
if [ -n "${CHRONOPIN_IMAGE:-}" ]; then
    echo "$image"
    docker run --rm --user 0 --network none -v "$name:/out" "$image" sh -ec '
        cp /usr/local/bin/chronopin /usr/local/bin/jobs /out/
        sha256sum /out/*'
else
    docker run --rm --network none -v "${CARGO_VOLUME:-cp-native-build}:/build:ro" -v "$name:/out" alpine sh -ec '
cp /build/target/release/chronopin /build/target/release/jobs /out/
sha256sum /out/*'
fi
docker run -d --rm --name "$db" --network "$name" --cpus 3 --memory 1800m \
    -e POSTGRES_DB=test -e POSTGRES_HOST_AUTH_METHOD=trust chronopin-postgis:17 \
    -c shared_buffers=256MB -c jit=off -c max_connections=48 -c work_mem=4MB \
    -c maintenance_work_mem=128MB -c fsync=off -c full_page_writes=off >/dev/null
n=0
until docker exec "$db" pg_isready -h 127.0.0.1 -U postgres -d test >/dev/null 2>&1; do
    n=$((n+1))
    [ "$n" -lt 60 ] || exit 1
    sleep 1
done
sql(){ docker exec -i "$db" psql -XqAt -v ON_ERROR_STOP=1 -U postgres -d test "$@"; }
app(){ docker run --rm --network "$name" -v "$name:/bench:ro" -e "DATABASE_URL=postgres://postgres@$db/test" "$@"; }
app -v "$PWD/scripts/db/schema:/repo/scripts/db/schema:ro" \
    -v "$PWD/src/server/data:/repo/src/server/data:ro" \
    -w /repo alpine /bench/jobs create:db >/dev/null
sql <<'SQL'
SELECT version();
CREATE SCHEMA bench;
ALTER DATABASE test SET search_path TO bench,public;
CREATE UNLOGGED TABLE bench."Pin" (
    id int PRIMARY KEY, "parentId" int, "utcStartDateTime" timestamptz,
    "utcCreatedDateTime" timestamptz, "utcDeletedDateTime" timestamptz,
    "allDay" boolean, location geography, "dateConfidence" text, "companyId" int, "userId" int
);
CREATE INDEX ON bench."Pin" ("utcStartDateTime", id);
CREATE INDEX ON bench."Pin" ("parentId") WHERE "parentId" IS NOT NULL;
CREATE UNLOGGED TABLE bench."PinBaseCache" (LIKE public."PinBaseCache");
CREATE INDEX ON bench."PinBaseCache" (id);
SQL
app -d --name "$web" --cpus 2 --memory 384m -e BIND=0.0.0.0:3080 alpine /bench/chronopin >/dev/null
docker run --rm --network none --cpus 2 --memory 512m \
    -v "$PWD/native/bench:/src:ro" -v "$name:/out" rust:alpine \
    rustc --edition=2024 -O /src/load.rs -o /out/load
measure(){
    docker run --rm --name "$name-client" --network "$name" --cpus 2 --memory 256m \
        --ulimit nofile=4096:4096 -v "$name:/bench:ro" \
        alpine /bench/load "$web:3080" "$high" || {
            docker logs "$web" 2>&1 | tail -10 >&2
            exit 1
        }
}
prev=0
for high in 100000 1000000 10000000; do
    echo "Loading to $high"
    sql -v low="$prev" -v high="$high" < native/bench/seed.sql
    measure
    prev=$high
done

# Optional paired comparison. Reuse the last database, client and exact
# cursor sequence. Restart the web process for each sample, including repeats.
if [ -n "${CHRONOPIN_COMPARE_IMAGE:-}" ]; then
    prior=$(docker image inspect -f '{{.Id}}' "$CHRONOPIN_COMPARE_IMAGE")
    echo "Comparison image $prior"
    docker run --rm --user 0 --network none -v "$name:/out" "$prior" sh -ec '
        cp /usr/local/bin/chronopin /out/previous
        sha256sum /out/previous'
    # Let post-load maintenance finish before either build is measured.
    sql -c 'VACUUM (ANALYZE) bench."Pin", bench."PinBaseCache"'
    for variant in previous current current previous current previous previous current; do
        case "$variant" in
          previous) binary=previous ;;
          current) binary=chronopin ;;
        esac
        echo "Paired $variant"
        docker rm -f "$web" >/dev/null
        app -d --name "$web" --cpus 2 --memory 384m -e BIND=0.0.0.0:3080 alpine "/bench/$binary" >/dev/null
        n=0
        until docker exec "$web" wget -qO /dev/null http://127.0.0.1:3080/health 2>/dev/null; do
            n=$((n+1))
            [ "$n" -lt 30 ] || exit 1
            sleep 1
        done
        measure
    done
fi
