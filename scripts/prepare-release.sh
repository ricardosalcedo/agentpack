#!/bin/bash
# Usage: scripts/prepare-release.sh v1.2.3 <directory of binaries>
# Checks the tag, then writes release-notes.md and <directory>/SHA256SUMS.
set -euo pipefail

TAG="$1"
DIR="$2"
VERSION="${TAG#v}"

if ! grep -qxF "version = \"${VERSION}\"" Cargo.toml; then
  echo "Tag ${TAG} doesn't match the version in Cargo.toml" >&2
  exit 1
fi

# The changelog section for this version, without its heading
awk -v heading="## ${VERSION}" '
  /^## / { found = ($0 == heading); next }
  found
' CHANGELOG.md > release-notes.md
if ! grep -q '[^[:space:]]' release-notes.md; then
  echo "CHANGELOG.md has no section for ${VERSION}" >&2
  exit 1
fi

cd "$DIR"
for target in linux-amd64 linux-arm64 darwin-amd64 darwin-arm64; do
  if [ ! -s "agentpack-${target}" ]; then
    echo "agentpack-${target} is missing" >&2
    exit 1
  fi
done
sha256sum agentpack-* > SHA256SUMS
cat SHA256SUMS
