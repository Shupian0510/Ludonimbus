#!/usr/bin/env bash
# Prepares the files that ship next to the Ludonimbus app on Linux and macOS
# (Windows: prepare-sidecars.ps1):
#   app/src-tauri/binaries/ludonimbus-run-<triple>   Steam launch wrapper, built here
#   app/src-tauri/binaries/ludusavi-<triple>         official Ludusavi release, checksum-verified
#   app/src-tauri/plugin/ludonimbus.star             Steam plugin, built by build-plugin.ps1
#   app/src-tauri/plugin/Ludonimbus-decky.zip        Decky plugin (Linux), built by build-decky.sh
#
# Usage:
#   scripts/prepare-sidecars.sh                       debug build; Ludusavi from its checksum-verified release
#   scripts/prepare-sidecars.sh --release             release build
#   scripts/prepare-sidecars.sh --ludusavi <file>     use a Ludusavi binary you already have
#   scripts/prepare-sidecars.sh --stand-ins           compile checks only (CI): empty files
#                                                     instead of Ludusavi and the plugins
#   scripts/prepare-sidecars.sh --no-steam-plugin     a build without the Steam (Millennium) plugin:
#                                                     ARM Linux, where Millennium and its packer don't run
set -euo pipefail

LUDUSAVI_VERSION=0.31.0
# SHA-256 of the official release assets (GitHub release asset digests).
LUDUSAVI_SHA256_LINUX=7322ff45d41eae7ae064a80d8c9ecccc5b8fb6fc090a603a66369cd4b054068d
LUDUSAVI_SHA256_MAC=5787e64d4c795180ab485535cae0b0ef6ee14d4fbe3813797a86913a37cc47f1
# SHA-256 of that version's source on crates.io, which build-ludusavi.sh
# builds for ARM.
LUDUSAVI_SHA256_CRATE=f0ff5110d9fe5df39aee500746a48613c5eb19ae60e6d8aec1b47caa7ab39acd

root="$(cd "$(dirname "$0")/.." && pwd)"
bin="$root/app/src-tauri/binaries"
plugin="$root/app/src-tauri/plugin/ludonimbus.star"
mkdir -p "$bin" "$(dirname "$plugin")"
triple="$(rustc -vV | sed -n 's/^host: //p')"

profile=debug
cargo_args=(build -p ludonimbus-runner)
ludusavi=""
stand_ins=0
no_steam_plugin=0
while [ $# -gt 0 ]; do
  case "$1" in
    --release) profile=release; cargo_args+=(--release) ;;
    --ludusavi) ludusavi="$2"; shift ;;
    --stand-ins) stand_ins=1 ;;
    --no-steam-plugin) no_steam_plugin=1 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

echo "Building ludonimbus-run ($profile, $triple)..."
cargo "${cargo_args[@]}"
cp "${CARGO_TARGET_DIR:-$root/target}/$profile/ludonimbus-run" "$bin/ludonimbus-run-$triple"

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

out="$bin/ludusavi-$triple"
if [ -n "$ludusavi" ]; then
  cp "$ludusavi" "$out"
elif [ "$stand_ins" = 1 ]; then
  [ -s "$out" ] || { : > "$out"; echo "WARNING: empty stand-in for Ludusavi (compile checks only, not for a release)"; }
else
  case "$(uname -s)" in
    Linux) os=linux; sum=$LUDUSAVI_SHA256_LINUX ;;
    Darwin) os=mac; sum=$LUDUSAVI_SHA256_MAC ;;
    *) echo "Unsupported system: $(uname -s)" >&2; exit 1 ;;
  esac
  # The release archive stays next to the sidecars. Every run checks it
  # against the pinned SHA-256 and unpacks Ludusavi from it again, so a
  # damaged copy or one of another version is downloaded again, never shipped.
  archive="$bin/ludusavi-$os.tar.gz"
  if [ ! -f "$archive" ] || [ "$(sha256 "$archive")" != "$sum" ]; then
    url="https://github.com/mtkennerly/ludusavi/releases/download/v$LUDUSAVI_VERSION/ludusavi-v$LUDUSAVI_VERSION-$os.tar.gz"
    echo "Downloading Ludusavi v$LUDUSAVI_VERSION from $url"
    curl -fsSL "$url" -o "$archive.part"
    got="$(sha256 "$archive.part")"
    if [ "$got" != "$sum" ]; then
      rm -f "$archive.part"
      echo "Ludusavi download checksum mismatch: $got" >&2
      exit 1
    fi
    mv -f "$archive.part" "$archive"
  fi
  echo "SHA256 verified: $sum"
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  tar -xzf "$archive" -C "$tmp"
  cp "$tmp/ludusavi" "$out"
fi
chmod +x "$bin/ludonimbus-run-$triple" "$out"

if [ ! -s "$plugin" ]; then
  if [ "$no_steam_plugin" = 1 ]; then
    : > "$plugin"
    echo "No Steam plugin in this build (the app hides it when the file is empty)"
  elif [ "$stand_ins" = 1 ]; then
    : > "$plugin"
    echo "WARNING: empty stand-in for the Steam plugin (compile checks only, not for a release)"
  else
    echo "The Steam plugin is missing: run scripts/build-plugin.ps1 (PowerShell 7) first" >&2
    exit 1
  fi
fi

# Linux: the Decky plugin the app carries (tauri.linux.conf.json).
decky="$root/app/src-tauri/plugin/Ludonimbus-decky.zip"
if [ "$(uname -s)" = Linux ] && [ ! -s "$decky" ]; then
  if [ "$stand_ins" = 1 ]; then
    : > "$decky"
    echo "WARNING: empty stand-in for the Decky plugin (compile checks only, not for a release)"
  else
    echo "The Decky plugin is missing: run scripts/build-decky.sh first" >&2
    exit 1
  fi
fi

echo "Sidecars ready in $bin"
ls -1 "$bin" | grep -- "-$triple" | sed 's/^/  /'
