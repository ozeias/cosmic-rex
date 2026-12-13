#!/usr/bin/env bash
# Update bundled program icons from a Simple Icons npm release: download it, verify its sha512,
# unpack it, and run `cargo run -p xtask -- simple-icons`.
#
#   mise run icons:update              # latest release (or: bash scripts/update-icons.sh)
#   mise run icons:update 16.40.0      # specific version
#
# Review changes to crates/cosmic/src/icons/simple.rs and docs/licenses/simple-icons.txt, run tests,
# and commit both files. Set SIMPLE_ICONS_REGISTRY to override the npm registry.
set -Eeuo pipefail

work=""
cleanup() { [[ -z $work ]] || rm -rf -- "$work"; }
trap cleanup EXIT

die() {
  echo "update-icons: $*" >&2
  exit 1
}

main() {
  local wanted=${1:-latest}
  local registry=${SIMPLE_ICONS_REGISTRY:-https://registry.npmjs.org}
  registry=${registry%/}/simple-icons
  [[ $# -le 1 ]] || die "usage: $0 [VERSION]"
  [[ $wanted == latest || $wanted =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "not a version: '$wanted'"
  local tool
  for tool in curl jq sha512sum base64 od tar cargo; do
    command -v "$tool" >/dev/null || die "needs $tool on PATH"
  done

  local root
  root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
  work=$(mktemp -d)

  local version integrity
  curl -fsSL --proto-redir =https "$registry/$wanted" -o "$work/release.json" || die "no release '$wanted' at $registry"
  version=$(jq -er '.version' "$work/release.json") || die "the registry named no version"
  integrity=$(jq -er '.dist.integrity' "$work/release.json") || die "the registry gave no checksum for $version"
  [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "the registry named an odd version: '$version'"
  [[ $integrity == sha512-* ]] || die "the registry gave no sha512 for $version"

  echo "Simple Icons $version"
  curl -fsSL --proto-redir =https "$registry/-/simple-icons-$version.tgz" -o "$work/package.tgz" \
    || die "could not download simple-icons $version"
  local expected actual
  expected=$(base64 -d <<<"${integrity#sha512-}" | od -An -v -tx1 | tr -d ' \n') || die "an unreadable checksum"
  actual=$(sha512sum -- "$work/package.tgz" | cut -d' ' -f1)
  [[ ${#expected} -eq 128 && $actual == "$expected" ]] || die "simple-icons $version does not match the registry's sha512"

  mkdir -- "$work/src"
  tar -xzf "$work/package.tgz" -C "$work/src" --no-same-owner || die "could not unpack simple-icons $version"
  [[ -d $work/src/package ]] || die "simple-icons $version has no package folder"

  cargo run --locked -q --manifest-path "$root/Cargo.toml" -p xtask -- simple-icons "$work/src/package"
  git -C "$root" diff --stat -- crates/cosmic/src/icons/simple.rs docs/licenses/simple-icons.txt
  echo "Run the tests, review the changes and commit both files."
}

main "$@"
