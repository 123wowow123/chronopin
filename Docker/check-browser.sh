#!/bin/sh
# Test the exact application and tools images offline.
set -eu
cd "$(dirname "$0")"
[ "$#" -gt 0 ] || { echo "Usage: $0 IMAGE [IMAGE ...]" >&2; exit 2; }
for image in "$@"; do
  echo "Checking $image"
  docker --context "${DOCKER_CONTEXT:-default}" run --rm --pull=never --network=none \
    --init --cap-drop=ALL --security-opt=no-new-privileges \
    --security-opt=seccomp=./chromium-seccomp.json \
    "$image" node .browser-check/scripts/checkBrowser.js
done
