#!/bin/sh
# Run against an isolated local Rust process with Redis enabled.
set -eu
port=${1:-13704}
case "$port" in ''|*[!0-9]*) exit 2;; esac
base="http://127.0.0.1:$port"
headers() {
    curl --noproxy '*' -fsS -o /dev/null -D - "$@" | tr -d '\r' | tr '[:upper:]' '[:lower:]'
}
headers -H 'Cookie: tz=UTC' "$base/" | grep -Eq '^x-home-cache: (hit|miss)$'
headers -H 'Cookie: tz=UTC' "$base/" | grep -q '^x-home-cache: hit$'
private_home() {
    response=$(headers "$@")
    printf '%s\n' "$response" | grep -q '^cache-control: private, no-store$'
    if printf '%s\n' "$response" | grep -q '^x-home-cache:'; then
        echo "Unexpected homepage cache use" >&2
        exit 1
    fi
}
private_home -H 'Cookie: tz=UTC; token=invalid' "$base/"
private_home -H 'Authorization: Bearer invalid' "$base/"
private_home -H 'Cookie: locale=es' "$base/"
private_home "$base/?lang=es"
for endpoint in main pins; do
    url="$base/api/$endpoint?from_date_time=2026-12-01T12:00:00.000Z&last_pin_id=1&probe=$$"
    headers "$url" | grep -q '^x-timeline-cache: miss$'
    headers "$url" | grep -q '^x-timeline-cache: hit$'
    headers -H 'Cookie: tz=Asia%2FTokyo' "$url" | grep -q '^x-timeline-cache: miss$'
    headers "$url&hasFavorite=1" | grep -q '^x-timeline-cache: bypass$'
done
echo 'Anonymous cache scope checks passed'
