#!/usr/bin/env bash
# Builds the Decky plugin (plugin-decky/) into the ZIP file Decky installs:
# one Ludonimbus/ folder with dist/, main.py, plugin.json, package.json and
# LICENSE. The Linux app carries it (app/src-tauri/plugin/Ludonimbus-decky.zip,
# see tauri.linux.conf.json; Settings › Big screen & Switch installs it), and
# releases publish it.
#
# Usage: scripts/build-decky.sh [<also copy to>]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/app/src-tauri/plugin/Ludonimbus-decky.zip"

cd "$root/plugin-decky"
npm ci
npm run build

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/Ludonimbus"
cp -r dist main.py plugin.json package.json "$stage/Ludonimbus/"
cp "$root/LICENSE" "$stage/Ludonimbus/"
mkdir -p "$(dirname "$out")"
rm -f "$out"
if command -v zip >/dev/null; then
  (cd "$stage" && zip -qr "$out" Ludonimbus)
else
  (cd "$stage" && python3 -m zipfile -c "$out" Ludonimbus)
fi
echo "Decky plugin: $out"
if [ -n "${1:-}" ]; then
  cp "$out" "$1"
  echo "  copied to $1"
fi
