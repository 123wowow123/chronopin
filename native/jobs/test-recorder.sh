# Source only after starting the test CLI in a private disposable container.
# The second container running pg_dump shares only this volume with the CLI.
docker exec -i "$name-cli" sh -eu <<'SETUP'
cat >/fixtures/test-jobs <<'WRAPPER'
#!/bin/sh
set -eu
printf '%s\n' "$1" >> /fixtures/test-commands
exec "$JOBS_REAL_BINARY" "$@"
WRAPPER
chmod 755 /fixtures/test-jobs
SETUP
record_results() {
    JOB_RUN_REPORT=${JOB_RUN_REPORT:-}
    JOB_HELP_REPORT=${JOB_HELP_REPORT:-}
    if [ -n "$JOB_RUN_REPORT" ]; then
        docker exec "$name-cli" cat /fixtures/test-commands >"$JOB_RUN_REPORT"
    fi
    if [ -n "$JOB_HELP_REPORT" ]; then
        docker exec "$name-cli" "$exe" --help >"$JOB_HELP_REPORT"
    fi
}
