#!/bin/bash
# What a release's tag says, as release.yml's jobs need it ("version=0.9.0-beta.1", "beta=true"). It fails when
# the tag does not go with the version in Cargo.toml, which has no "-beta.1", or has no release notes.
#
#   scripts/read_tag.sh v0.9.0-beta.1
set -euo pipefail
cd "$(dirname "$0")/.."
fail() { echo "::error::$1" >&2; exit 1; }

version="${1#v}"
number="${version%%-*}"
grep -qxF "version = \"$number\"" Cargo.toml || fail "Cargo.toml does not have version $number, which the tag $1 is for"
notes=".github/release-notes/$1.md"
[ -s "$notes" ] || fail "$notes is missing: write the release notes, commit them and tag again"

echo "version=$version"
if [ "$version" = "$number" ]; then echo beta=false; else echo beta=true; fi
