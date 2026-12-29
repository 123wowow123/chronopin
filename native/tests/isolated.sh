#!/bin/sh
# From the repository root. Build in Docker, then disconnect all test services
# from outside networks. No host connection strings or secrets are inherited.
set -eu
cd "$(dirname "$0")/../.."
name=cp-roundtrip-$$
volume=${CARGO_VOLUME:-cp-native-build}
case "${PROFILE:-release}" in
  dev) target=/build/dev; bin=$target/debug; flags= ;;
  release) target=/build/target; bin=$target/release; flags=--release ;;
  *) echo "Use PROFILE=dev or PROFILE=release" >&2; exit 1 ;;
esac
build() {
  docker run --rm --network "$1" -v "$PWD/native:/app:ro" -v "$volume:/build" \
    -v "$PWD/scripts/boundaries:/scripts/boundaries:ro" \
    -v "$PWD/scripts/construction:/scripts/construction:ro" -v "$PWD/docs/research:/docs/research:ro" \
    -v "$PWD/scripts/music:/scripts/music:ro" -v "$PWD/scripts/people/data:/scripts/people/data:ro" \
    -v "$PWD/scripts/restaurants:/scripts/restaurants:ro" -v "$PWD/src/server/data:/src/server/data:ro" \
    -v "$PWD/docs/restaurant-china-guides.json:/docs/restaurant-china-guides.json:ro" \
    -v "$PWD/docs/datacenter-stats-research-2026-10-21.json:/docs/datacenter-stats-research-2026-10-21.json:ro" \
    -w /app -e CARGO_BUILD_JOBS -e CARGO_TARGET_DIR="$target" -e CARGO_PROFILE_DEV_DEBUG=0 -e PROFILE_FLAGS="$flags" -e CARGO_HOME=/build/cargo \
    -e DATABASE_URL -e SESSION_SECRET -e REDIS_URL -e APPLE_KEY rust:1.101-alpine sh -ec "$2"
}
cleanup() {
  docker rm -fv "$name-web" "$name-db" "$name-redis" >/dev/null 2>&1 || :
  docker network rm "$name" >/dev/null 2>&1 || :
}
unset DATABASE_URL SESSION_SECRET REDIS_URL APPLE_KEY
# A warm Cargo volume can also be tested with all outbound networking disabled.
case "${OFFLINE_BUILD:-0}" in
  0) network=bridge; setup='apk add --no-cache musl-dev' ;;
  1) network=none; setup='export CARGO_NET_OFFLINE=true' ;;
  *) echo "Use OFFLINE_BUILD=0 or OFFLINE_BUILD=1" >&2; exit 1 ;;
esac
# The container invokes sh -ec, so a failed command stops the build.
build "$network" "$setup"'
  cargo test $PROFILE_FLAGS --locked --bins
  cargo build $PROFILE_FLAGS --locked --bins
  cargo test $PROFILE_FLAGS --locked \
    --test roundtrip --test pages --test extra_alerts --test billing --no-run
'
docker network create --internal "$name" >/dev/null
trap cleanup EXIT
trap 'exit 1' INT TERM
POSTGRES_PASSWORD=$(openssl rand -hex 24)
SESSION_SECRET=$(openssl rand -hex 32)
DATABASE_URL="postgres://postgres:$POSTGRES_PASSWORD@cp-rust-test-db/chronopin"
export POSTGRES_PASSWORD SESSION_SECRET DATABASE_URL
docker run -d --name "$name-db" --network "$name" --network-alias cp-rust-test-db \
  -e POSTGRES_PASSWORD -e POSTGRES_DB=chronopin chronopin-postgis:17 >/dev/null
docker run -d --name "$name-redis" --network "$name" --network-alias cp-rust-test-redis \
  redis:7-alpine redis-server --save '' --appendonly no >/dev/null
i=0
until docker exec "$name-db" pg_isready -h 127.0.0.1 -U postgres -d chronopin >/dev/null; do
  i=$((i+1))
  [ "$i" -lt 60 ] || exit 1
  sleep 1
done
docker run --rm --network "$name" -e DATABASE_URL -v "$PWD:/repo:ro" -w /repo \
  -v "$volume:/build:ro" alpine $bin/jobs create:db
docker run -d --name "$name-web" --network "$name" --network-alias cp-test-web \
  -e DATABASE_URL -e SESSION_SECRET -e STRIPE_WEBHOOK_SECRET=test-events-only \
  -e APPLE_ID=test.chronopin.web -e APPLE_TEAM_ID=test-only \
  -e APPLE_KEY_ID=test-only -e APPLE_KEY=offline-only \
  -e CHRONOPIN_OFFLINE=1 -e BIND=0.0.0.0:3080 -e SITE_URL=http://cp-test-web:3080 \
  -e CHRONOPIN_ROOT=/repo -v "$PWD/public:/repo/public:ro" \
  -v "$PWD/src/server/data:/repo/src/server/data:ro" -v "$volume:/build:ro" \
  alpine "$bin/chronopin" >/dev/null
docker exec -i "$name-web" sh -s -- "$bin/chronopin" < native/tests/replicas.sh
# Keep all OAuth test credentials ephemeral and limited to the isolated test runner.
APPLE_KEY=$(openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256)
REDIS_URL=redis://cp-rust-test-redis:6379/0
export APPLE_KEY REDIS_URL
build "$name" '
  cargo test --offline --locked $PROFILE_FLAGS --bin chronopin -- \
    shared_auth_cycle pool_saturation_cycle fragment_cache_cycle --ignored
  APPLE_ID=test.chronopin.web APPLE_IOS_ID=com.chronopin.app APPLE_KEY_ID=fixture APPLE_TEAM_ID=fixture \
    cargo test --offline --locked $PROFILE_FLAGS --bin chronopin apple_provider_cycle -- --ignored
  cargo test --offline --locked $PROFILE_FLAGS --bin jobs sql_cycle -- --ignored
  cargo test --offline --locked $PROFILE_FLAGS --bin chronopin apple_account_cycle -- --ignored
  cargo test --offline --locked $PROFILE_FLAGS \
    --test roundtrip --test pages --test extra_alerts --test billing -- --ignored
' || {
  docker logs "$name-web"
  exit 1
}
