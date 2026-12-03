#!/usr/bin/env bash
# The Linux half of the workspace cleanup (docs/development.md). On Windows,
# clean-workspace.ps1 runs it inside WSL; on Linux run it directly.
#
#   scripts/clean-workspace.sh            report only, changes nothing
#   scripts/clean-workspace.sh --apply    clean
#
# It only removes
#   - cargo's build folders under ~/target/ludonimbus*, when they are over the
#     limit and not used for 30 minutes, or not used for 3 days
#   - test folders named ~/ludo-*/<name>-<unix time>, 3 days old
set -euo pipefail

apply=0
max_gb=10
busy_minutes=30
idle_days=3
while [ $# -gt 0 ]; do
  case "$1" in
    --apply) apply=1 ;;
    --max-gb) max_gb="$2"; shift ;;
    --busy-minutes) busy_minutes="$2"; shift ;;
    --idle-days) idle_days="$2"; shift ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

now=$(date +%s)
freed_kb=0

say() { printf '%-7s %7s  %s%s\n' "$1" "$2" "$3" "${4:+  ($4)}"; }
size_kb() { { du -skx "$1" 2>/dev/null || true; } | cut -f1; }
human() { awk -v k="$1" 'BEGIN { printf "%.1fG", k / 1048576 }'; }

# target/<profile> and target/<triple>/<profile>: the folders cargo builds into.
profiles() {
  local dir
  for dir in "$1"/*/ "$1"/*/*/; do
    if [ -f "$dir.cargo-lock" ] || [ -f "$dir.cargo-build-lock" ]; then echo "${dir%/}"; fi
  done
}

# When cargo last built in these folders: the newest of what it touches on
# every build.
last_used() {
  { find "$@" -maxdepth 2 -printf '%T@\n' 2>/dev/null || true; } | awk '$1 > m { m = $1 } END { printf "%d", m }'
}

# A build running in this profile folder holds one of these locks.
building() {
  local f
  for f in "$1"/.cargo-lock "$1"/.cargo-build-lock "$1"/.cargo-artifact-lock; do
    [ -f "$f" ] || continue
    flock -n "$f" true || return 0
  done
  return 1
}

remove() { # path kb why
  if [ "$apply" = 0 ]; then
    say "would" "$(human "$2")" "$1" "$3"
  elif rm -rf --one-file-system -- "$1"; then
    say "removed" "$(human "$2")" "$1" "$3"
  else
    say "FAILED" "$(human "$2")" "$1" "$3"
    return 0
  fi
  freed_kb=$((freed_kb + $2))
}

shopt -s nullglob

for target in "$HOME"/target/ludonimbus*/; do
  target=${target%/}
  # Cargo marks every target folder it makes; anything without the mark isn't one.
  grep -qs 'created by cargo' "$target/CACHEDIR.TAG" || continue
  mapfile -t built < <(profiles "$target")
  [ ${#built[@]} -gt 0 ] || continue
  total=$(size_kb "$target")
  idle=$((now - $(last_used "${built[@]}")))
  if [ "$idle" -ge $((idle_days * 86400)) ]; then
    why="not used for $((idle / 86400)) days"
  elif [ "$total" -ge $((max_gb * 1048576)) ] && [ "$idle" -ge $((busy_minutes * 60)) ]; then
    why="over $max_gb GB"
  else
    say "keep" "$(human "$total")" "$target" "used $((idle / 60)) min ago, limit $max_gb GB"
    continue
  fi
  # Profile folders only: packages someone put into target/ stay.
  for profile in "${built[@]}"; do
    if building "$profile"; then
      say "keep" "$(human "$(size_kb "$profile")")" "$profile" "a build is running"
    else
      remove "$profile" "$(size_kb "$profile")" "$why"
    fi
  done
done

for dir in "$HOME"/ludo-*/*/; do
  dir=${dir%/}
  [[ "$dir" =~ -([0-9]{10})$ ]] || continue
  age=$((now - BASH_REMATCH[1]))
  [ "$age" -ge $((idle_days * 86400)) ] || continue
  if grep -q " $dir/\| $dir " /proc/mounts; then
    say "keep" "-" "$dir" "something is mounted in it"
    continue
  fi
  remove "$dir" "$(size_kb "$dir")" "test folder, $((age / 86400)) days old"
done

[ "$apply" = 1 ] && verb=freed || verb="to free"
echo "Linux: $(human "$freed_kb") $verb"
