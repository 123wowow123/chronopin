#!/bin/sh
# From the repository root. Build in Docker, then disconnect all test services
# from outside networks. No host connection strings or secrets are inherited.
set -eu
cd "$(dirname "$0")/../.."
name=cp-roundtrip-$$
volume=${CARGO_VOLUME:-cp-native-build}
build() {
  docker run --rm --network "$1" -v "$PWD/native:/app:ro" -v "$volume:/build" \
    -w /app -e CARGO_TARGET_DIR=/build/target -e CARGO_HOME=/build/cargo \
    -e DATABASE_URL -e SESSION_SECRET rust:1.101-alpine sh -ec "$2"
}
cleanup() {
  docker rm -fv "$name-web" "$name-db" >/dev/null 2>&1 || :
  docker network rm "$name" >/dev/null 2>&1 || :
}
unset DATABASE_URL
build bridge 'apk add --no-cache musl-dev && cargo test --release --locked --bins && cargo build --release --locked --bins && cargo test --release --locked --test roundtrip --test pages --test extra_alerts --no-run'
docker network create --internal "$name" >/dev/null
trap cleanup EXIT
trap 'exit 1' INT TERM
POSTGRES_PASSWORD=$(openssl rand -hex 24)
SESSION_SECRET=$(openssl rand -hex 32)
DATABASE_URL="postgres://postgres:$POSTGRES_PASSWORD@cp-rust-test-db/chronopin"
export POSTGRES_PASSWORD SESSION_SECRET DATABASE_URL
docker run -d --name "$name-db" --network "$name" --network-alias cp-rust-test-db \
  -e POSTGRES_PASSWORD -e POSTGRES_DB=chronopin chronopin-postgis:17 >/dev/null
i=0
until docker exec "$name-db" pg_isready -h 127.0.0.1 -U postgres -d chronopin >/dev/null; do
  i=$((i+1))
  [ "$i" -lt 60 ] || exit 1
  sleep 1
done
docker run --rm --network "$name" -e DATABASE_URL -v "$PWD:/repo:ro" -w /repo \
  -v "$volume:/build:ro" alpine /build/target/release/jobs create:db
docker run -d --name "$name-web" --network "$name" --network-alias cp-test-web \
  -e DATABASE_URL -e SESSION_SECRET -e CHRONOPIN_OFFLINE=1 -e BIND=0.0.0.0:3080 -e SITE_URL=http://cp-test-web:3080 \
  -v "$volume:/build:ro" alpine /build/target/release/chronopin >/dev/null
build "$name" 'cargo test --offline --locked --release --test roundtrip --test pages --test extra_alerts -- --ignored' || {
  docker logs "$name-web"
  exit 1
}
