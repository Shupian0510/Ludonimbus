#!/usr/bin/env bash
# WebKitGTK, which shows the window on Linux, loads the system's SQLite. The
# sync records bring their own (crates/core/src/ledger). Its names must not be
# among those that the program offers to others: the system's calls would end
# up in it (app/src-tauri/build.rs). Not every linker does that alike, so what
# users get is looked at too.
#
# Usage: scripts/check-own-sqlite.sh target/debug/ludonimbus-app
set -euo pipefail

shown="$(nm -D --defined-only "$1")"
if grep sqlite3_ <<< "$shown"; then
  echo "::error::The window would use Ludonimbus's own SQLite instead of the system's."
  exit 1
fi
