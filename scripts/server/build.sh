#!/usr/bin/env bash
# Build the image of Mother Claude's HTTP API for a Linux server
# (docs/SERVER.md) from a commit's files, for linux/amd64:
#
#   scripts/server/build.sh [REF]        # HEAD by default
#
# Only committed files go in (git archive), so the image is that commit's;
# it is tagged mother-claude-server:<short sha>. Needs Docker with BuildKit.
# On Apple silicon it builds under emulation: about 6 minutes once the
# build's caches are warm. JOBS (2 by default) is how many compiles run at
# once; each takes 1–2 GB.
set -euo pipefail

root=$(git rev-parse --show-toplevel)
ref=${1:-HEAD}
sha=$(git -C "$root" rev-parse --short=7 "$ref^{commit}")
if [ "$ref" = HEAD ] && [ -n "$(git -C "$root" status --porcelain --untracked-files=no)" ]; then
  echo "note: uncommitted changes are not in the image (it is $sha's files)" >&2
fi

ctx=$(mktemp -d)
trap 'rm -rf "$ctx"' EXIT
git -C "$root" archive "$sha" | tar -x -C "$ctx"

docker build --platform linux/amd64 --build-arg JOBS="${JOBS:-2}" \
  -f "$ctx/scripts/server/Dockerfile" -t "mother-claude-server:$sha" "$ctx"

size=$(docker image inspect "mother-claude-server:$sha" --format '{{.Size}}')
echo "mother-claude-server:$sha ($((size / 1000000)) MB)"
