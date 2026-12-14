#!/usr/bin/env bash
# Builds Ludusavi from its source, for a system it publishes no program for:
# ARM Linux. prepare-sidecars.sh --ludusavi takes the result. A build takes
# minutes, so linux-package.yml (which also has the packages it needs) keeps
# <dir> for a later one.
#
# Usage:
#   scripts/build-ludusavi.sh <dir>           builds <dir>/ludusavi
#   scripts/build-ludusavi.sh --check <dir>   may the one kept there be used instead?
#   scripts/build-ludusavi.sh --key           the name to keep it under
#
# It may when the same tools would make it from the same source, and it is
# unchanged: made-from.txt next to it has all of that and its checksum. This
# finds a stale or a damaged one. It is no signature, so keep <dir> only
# where nobody else can write.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
pinned() { sed -n "s/^$1=//p" "$root/scripts/prepare-sidecars.sh"; }
checksum() { sha256sum "$1" | cut -d' ' -f1; }
version="$(pinned LUDUSAVI_VERSION)"
crate="$(pinned LUDUSAVI_SHA256_CRATE)"

# The compilers see nothing else of the environment. A RUSTFLAGS or CFLAGS
# set somewhere would make another program, and Ludusavi's own build reads
# LUDUSAVI_VERSION.
env=()
for name in PATH HOME CARGO_HOME RUSTUP_HOME RUSTUP_TOOLCHAIN HTTPS_PROXY https_proxy; do
  if [ -n "${!name:-}" ]; then env+=("$name=${!name}"); fi
done
clean() { env -i "${env[@]}" "$@"; }

made_from="$(
  set -e
  echo "ludusavi $version, crate $crate"
  clean rustc -vV
  clean cargo -V
  clean cc --version | sed -n 1p
  clean ldd --version | sed -n 1p
  echo "build-ludusavi.sh $(checksum "$0")"
)"

# What made-from.txt has to say about the program that is in $dir now.
label() {
  echo "$made_from"
  echo "program $(checksum "$dir/ludusavi")"
}
runs() { [ "$("$dir/ludusavi" --version)" = "ludusavi $version" ]; }

case "${1:-}" in
  --key)
    triple="$(clean rustc -vV | sed -n 's/^host: //p')"
    echo "ludusavi-$version-$triple-$(echo "$made_from" | sha256sum | cut -c1-16)"
    exit
    ;;
  --check)
    dir="${2:?which folder?}"
    if [ ! -e "$dir/made-from.txt" ]; then
      echo "No Ludusavi from an earlier build"
      exit 1
    fi
    # diff prints what is different.
    if label | diff "$dir/made-from.txt" - && runs; then
      echo "Ludusavi $version from an earlier build, SHA-256 $(checksum "$dir/ludusavi")"
      exit
    fi
    echo "The Ludusavi from an earlier build can't be used"
    exit 1
    ;;
  "" | -*)
    echo "Usage: $0 [--check] <dir> | --key" >&2
    exit 2
    ;;
esac
dir="$1"
mkdir -p "$dir"
rm -f "$dir/made-from.txt" "$dir/ludusavi"

# crates.io's index has a checksum for every crate, and Cargo checks the
# download against it. The lock file inside has those of everything Ludusavi
# needs. So when the index has the pinned one, all of the source is known.
listed="$(curl -fsSL --retry 3 https://index.crates.io/lu/du/ludusavi | grep -F "\"vers\":\"$version\"" | grep -o '"cksum":"[0-9a-f]*"' | cut -d'"' -f4 || true)"
if [ "$listed" != "$crate" ]; then
  echo "Ludusavi $version on crates.io has the SHA-256 ${listed:-(none found)}, prepare-sidecars.sh pins $crate" >&2
  exit 1
fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
clean cargo install ludusavi --locked --version "$version" --root "$work"
mv "$work/bin/ludusavi" "$dir/ludusavi"
if ! runs; then
  echo "The new Ludusavi doesn't start or isn't version $version" >&2
  exit 1
fi
# Last, so that what an interrupted build leaves behind is never used.
label > "$dir/made-from.txt"
echo "Ludusavi $version built from source, SHA-256 $(checksum "$dir/ludusavi")"
