#!/bin/sh
# SPDX-License-Identifier: FSL-1.1-ALv2

set -eu

if [ "$#" -ne 1 ]; then
  echo "Usage: mise run dictionary-update <path-to-artifact.json>" >&2
  exit 2
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp -- "$1" "$tmp/artifact.json"

cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"

# build.rs validates the artifact, so a bad one fails here before any tracked
# file is written.
export HOSTSTAMP_ARTIFACT_PATH="$tmp/artifact.json"
cargo run --locked -p hoststamp -- notices > "$tmp/notices.md"
cargo run --locked -p hoststamp -- category-table > "$tmp/table.md"

awk -v table="$tmp/table.md" '
  /^\|/ {
    if (!done) while ((getline line < table) > 0) print line
    done = 1
    next
  }
  { print }
' docs/dictionaries.md > "$tmp/dictionaries.md"

cat "$tmp/artifact.json" > crates/hoststamp-core/data/artifact.json
cat "$tmp/notices.md" > THIRD-PARTY-NOTICES.md
cat "$tmp/dictionaries.md" > docs/dictionaries.md
