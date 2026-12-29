# Sourced by the jobs suites from the repository root. Keep the mount and
# executable available for both the regular CLI and the pg_dump fixture.
jobs_binary() {
    if [ -n "${JOBS_BINARY:-}" ]; then
        binary=$JOBS_BINARY:/jobs:ro
        exe=/jobs
        return
    fi

    binary=${CARGO_VOLUME:-cp-native-build}:/build:ro
    case "${PROFILE:-release}" in
        dev) default_target=dev/debug ;;
        *) default_target=target/release ;;
    esac
    exe=${JOBS_EXE:-/build/${JOBS_BUILD_TARGET:-$default_target}/jobs}
}

cleanup_jobs_stack() {
    docker rm -f "$name-cli" "$db" >/dev/null 2>&1 || :
    docker network rm "$name" >/dev/null 2>&1 || :
    docker volume rm "$name" >/dev/null 2>&1 || :
}

start_jobs_db() {
    docker run -d --rm --name "$db" --network "$name" "$@" \
        --tmpfs /var/lib/postgresql/data:rw,size=768m \
        -e POSTGRES_DB=test -e POSTGRES_HOST_AUTH_METHOD=trust chronopin-postgis:17 >/dev/null
    n=0
    until docker exec "$db" pg_isready -h 127.0.0.1 -U postgres -d test >/dev/null 2>&1; do
        n=$((n+1))
        [ "$n" -lt 60 ] || exit 1
        sleep 1
    done
}

start_jobs_stack() {
    name=cp-$1-test-$$
    db=$name-db
    jobs_binary
    docker network create --internal "$name" >/dev/null
    trap cleanup_jobs_stack EXIT
    trap 'exit 1' INT TERM
    docker volume create "$name" >/dev/null

    case "$1" in
        jobs)
            db_host=cp-rust-test-db
            start_jobs_db --network-alias "$db_host"
            set -- -v "$PWD/scripts/hotels:/repo/scripts/hotels:ro" \
                -v "$PWD/scripts/restaurants:/repo/scripts/restaurants:ro" \
                -v "$PWD/docs/restaurant-china-guides.json:/repo/docs/restaurant-china-guides.json:ro"
            ;;
        media)
            db_host=$db
            start_jobs_db
            set -- -e CHRONOPIN_OFFLINE=1
            ;;
        *) echo 'Unknown jobs test suite' >&2; exit 1 ;;
    esac
    docker run --rm -d --name "$name-cli" --network "$name" -v "$binary" "$@" \
        -v "$PWD/scripts/industry:/repo/scripts/industry:ro" \
        -v "$PWD/scripts/db/schema:/repo/scripts/db/schema:ro" \
        -v "$PWD/src/server/data:/repo/src/server/data:ro" \
        -v "$name:/fixtures" -w /repo -e "DATABASE_URL=postgres://postgres@$db_host/test" \
        -e SESSION_SECRET=test-secret-never-deployed -e "JOBS_REAL_BINARY=$exe" \
        -e RUN=/fixtures/test-jobs alpine sleep infinity >/dev/null
    . native/jobs/test-recorder.sh
}

sql() {
    docker exec -i "$db" psql -v ON_ERROR_STOP=1 -U postgres -d test -At "$@"
}

cli() {
    docker exec -i "$name-cli" sh -eu
}
