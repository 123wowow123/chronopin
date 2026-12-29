#!/bin/sh
# Run inside the isolated test application. Both processes inherit the private
# database and session secret, and listen on different loopback ports.
set -eu
test "$SITE_URL" = http://cp-test-web:3080
test "$CHRONOPIN_OFFLINE" = 1
BIND=127.0.0.1:3081 "$1" >/dev/null 2>&1 &
pid=$!
trap 'kill -TERM "$pid" 2>/dev/null || :; wait "$pid" || :' EXIT
i=0
until wget -qO /dev/null http://127.0.0.1:3081/health 2>/dev/null; do
    kill -0 "$pid"
    i=$((i+1))
    [ "$i" -lt 30 ] || exit 1
    sleep 1
done
i=0
while [ "$i" -lt 16 ]; do
    port=$((3080+i%2))
    status=$(wget -S -O /dev/null --header='Content-Type: application/json' \
        --post-data='{"email":"test-replicas@example.invalid","password":""}' \
        "http://127.0.0.1:$port/auth/local" 2>&1 | awk '/HTTP\/1.[01]/ {print $2;exit}')
    if [ "$i" -lt 15 ]; then test "$status" = 401; else test "$status" = 429; fi
    i=$((i+1))
done
echo "Cross-process login limit passed, 15 invalid empty test submissions and then 429"
