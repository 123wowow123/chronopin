#!/bin/sh
# Regenerate the verb list directly from the legacy Git tree.
set -eu
cd "$(dirname "$0")/../.."
git grep -E '^export (const |(async )?function )(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)([^A-Z_]|$)' "${1:-6765693}" -- 'src/app/*route.ts' |
 awk -F: '{split($3,a," "); method=a[2]=="async"?a[4]:a[3]; sub(/\(.*/,"",method); print method, $2}'
