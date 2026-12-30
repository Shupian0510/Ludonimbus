#!/bin/sh
# Everything the trial has to show on a Linux PC, a Steam Deck or DroidDeck, one after the other: sh jobs.sh [quick]
# Nothing has to be built or installed: the programs are in the folder bin. About 15 minutes on a PC, longer on a handheld; quick: two, to see whether it runs.
# It works in ~/.local/share/ledgertrial, a folder of its own on the disk where the program keeps its data, and removes it at the end.
# The results go to the folder "results" beside this file, one text file for each command, and what matters to the end of the screen.
cd "$(dirname "$0")" || exit 1
B="$PWD/bin/ledgertrial-linux-$(uname -m)"; [ -f "$B" ] || { echo "there is no program for $(uname -m) in bin"; exit 1; }
chmod +x "$B" 2>/dev/null; if ! "$B" > /dev/null 2>&1; then cp "$B" "$HOME/ledgertrial-program" && chmod +x "$HOME/ledgertrial-program"; B="$HOME/ledgertrial-program"; fi
WHERE="${WHERE:-$HOME/.local/share/ledgertrial}"; export WHERE; mkdir -p "$WHERE" results || exit 1
one() { # <settings> <command>
  n=$(echo "$*" | tr " =" "--"); echo "$(date +%H:%M:%S)  $*"; s=$1; shift
  env $s "$B" "$@" > "results/$n.txt" 2>&1; echo "ended with $?" >> "results/$n.txt"
}
{ uname -srm; grep -h PRETTY_NAME /etc/os-release; grep -m1 "model name\|Hardware" /proc/cpuinfo; df -T "$WHERE" | tail -1 | awk '{print $2}'; "$B"; } > results/machine.txt 2>&1
if [ "$1" = quick ]; then
  for c in who "kill ledger 20 5" "each ledger 10" "full ledger 10" "fail ledger 10" "many ledger 4 10 1" "mend 4 4 1" "stop ledger 10" "damage 10 1" "queue 2 20 2" "time ledger 20"; do one EVERY=25 $c; done
else
  one A=1 who
  # How long: nothing else should run meanwhile.
  for r in 1 2 3; do for g in 100 500; do one ROUND=$r time ledger $g; done; done
  one A=1 time files 500
  for c in "2 20 20" "4 0 20" "8 0 20"; do one A=1 queue $c; done
  # Whether all is right after whatever goes wrong.
  for c in "kill ledger 100 300" "each ledger 40" "full ledger 20" "fail ledger 20" "many ledger 4 200" "many ledger 4 100 1" "many ledger 4 100 4" "many ledger 8 100" "mend 4 40" "mend 4 30 1" "mend 8 20" \
           "stop ledger 40" "left 4 2" "left 6 1" "damage 100 5"; do one A=1 $c; done
  for k in 1 2; do for c in "kill ledger 100 60" "many ledger 4 60" "mend 4 40"; do one NO_LOCKS=$k $c; done; done
  if unshare --user --map-current-user --pid --fork --mount-proc true 2>/dev/null; then for c in "many ledger 4 100" "left 4 1"; do one SANDBOX=1 $c; done
  else echo "no sandboxes can be made here (unshare): two commands left out" | tee results/no-sandbox.txt; fi
fi
rm -rf "$WHERE" "$HOME/ledgertrial-program"
echo; echo "== ended with an error (nothing should stand here):"; grep -L "ended with 0" results/*.txt | grep -v "machine\|no-sandbox"
echo "== wrong (nothing should stand here):"; grep -HE "(disagree|unreadable|done and gone|somebody else's|errors|errors [0-9]+ and|wrong or failed:|two in at once|not in at all) [1-9]|ended by itself" results/*.txt | cut -c1-300
echo "== before a game starts, in ms, the limit is 5 (only that game is picked out of the old files: how the program will do it):"; grep -h "with only this game" results/*.txt
echo "== the same with the old files read whole, only to compare:"; grep -h "BEFORE A GAME" results/*.txt
echo "== how long one waits for the others:"; grep -h "programs, each writes" results/*.txt
echo "all done: give back the folder results"
