#!/bin/sh
# Run both jobs suites. Capture command names only, never arguments or credentials.
set -eu
cd "$(dirname "$0")/../.."
export LC_ALL=C
mkdir -p .scrape
reports=$(mktemp -d .scrape/job-checks.XXXXXXXX)
trap 'rm -f "$reports/core" "$reports/media" "$reports/help" "$reports/expected" "$reports/seen" "$reports/missing"; rmdir "$reports"' EXIT
trap 'exit 1' INT TERM
JOB_RUN_REPORT=$reports/core JOB_HELP_REPORT=$reports/help sh native/jobs/test.sh
JOB_RUN_REPORT=$reports/media JOBS_EXE=/build/${JOBS_BUILD_TARGET:-target/release}/jobs sh native/jobs/test-entertainment.sh
tr -cs 'a-zA-Z0-9_:-' '\n' <"$reports/help" | grep -E '^([a-z][a-z0-9_-]*(:[a-z][a-z0-9_-]*)+|warm|earthquakes)$' | sort -u >"$reports/expected"
cat "$reports/core" "$reports/media" | sort -u >"$reports/seen"
# This authenticated job runs separately in the page integration test.
comm -23 "$reports/expected" "$reports/seen" >"$reports/missing"
sed '/^restaurants:specials$/d' "$reports/missing" >"$reports/media"
mv "$reports/media" "$reports/missing"
if [ -s "$reports/missing" ]; then
    echo 'No invocation in either job suite for' >&2
    cat "$reports/missing" >&2
    exit 1
fi
# Detect removed commands as well as additions without tests.
awk -F '\t' '$2 == "jobs" {print $1}' native/jobs/COMMANDS.tsv | sort -u >"$reports/core"
comm -23 "$reports/core" "$reports/expected" >"$reports/missing"
if [ -s "$reports/missing" ]; then
    echo 'Original commands missing from jobs help' >&2
    cat "$reports/missing" >&2
    exit 1
fi
echo "$(comm -12 "$reports/seen" "$reports/expected" | wc -l | tr -d ' ') distinct jobs commands exercised in the two shell suites"
