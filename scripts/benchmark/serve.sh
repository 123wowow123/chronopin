#!/bin/sh
# Run in a disposable checkout on the SD card, against local test services.
set -eu
case "${1-}" in
  baseline) export PORT=13701 TIMELINE_CACHE_URL='' ;;
  branch) export PORT=13703 TIMELINE_CACHE_URL=http://127.0.0.1:17080 ;;
  *) echo "Usage: sh serve.sh baseline|branch" >&2; exit 2 ;;
esac
export HOSTNAME=127.0.0.1 NEXT_TELEMETRY_DISABLED=1 ALLOW_LOCAL_IMAGES=1
mkdir -p .scrape
export TMPDIR="$PWD/.scrape"
node --env-file=.env.local -e '
  if (!["localhost", "127.0.0.1", "[::1]"].includes(new URL(process.env.DATABASE_URL).hostname))
    throw Error("Benchmark requires local PostgreSQL");
'
npm run build
dir="$PWD/.next/standalone"
ln -s "$PWD/public" "$dir/public"
ln -s "$PWD/.next/static" "$dir/.next/static"
exec node --env-file=.env.local "$dir/server.js"
