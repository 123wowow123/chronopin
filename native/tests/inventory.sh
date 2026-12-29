#!/bin/sh
# Print a stable inventory for a specific legacy revision.
set -eu
cd "$(dirname "$0")/../.."
git ls-tree -r --name-only "${1:-6765693}" src/app | grep -E '/(route.ts|page.tsx)$'
