#!/usr/bin/env python3
"""Stories that walking at random hardly ever meets: each is gone through with all rules, and with each of the rules left out that it needs (`list`: one
more is added). stories.py"""
import os, subprocess, sys
here = os.path.dirname(os.path.abspath(__file__))
CARRY = ["B plays", "somebody copies B's saves to A by hand", "A plays", "somebody copies A's saves to C by hand", "C syncs", "B syncs", "B picks mine"]
OPEN = ["E plays", "E syncs", "A syncs", "A: the user goes back to l1", "A syncs", "D syncs", "D plays, slept, and Steam put E's saves in meanwhile, which nobody saw", "D syncs"]
STORIES = [
    (["mute"], "hand", "A is turned off to keep what it has, B plays on from the same, and is turned on with A before its saves are uploaded",
     ["A: the user turns it off", "A syncs", "B looks at the devices' files", "B plays", "B: the user turns on syncing with A", "A syncs"]),
    (["whole", "origin"], "hand", "saves go by hand from B to A, are played on there, go on to C, and the user of B gives those up; the first upload of B's is cleared away",
     CARRY + ["#2 is cleared out of the cloud", "A plays", "A syncs"]),
    (["anew"], "hand", "the same, and the user of B goes back to them once more after C has played",
     CARRY + ["C syncs", "C plays", "C syncs", "B syncs", "B: the user goes back to b1|l1", "B syncs", "#2 is cleared out of the cloud", "#3 is cleared out of the cloud", "A plays", "A syncs"]),
    (["oldall"], "old", "the same, and the one who gives them up is on 1.1.1",
     ["A: the user turns on syncing with C", "A picks mine", "C syncs", "O plays", "somebody copies O's saves to A by hand", "A plays", "somebody copies A's saves to C by hand", "C syncs", "O syncs", "O picks mine", "A plays", "A syncs"]),
    (["moves+cut"], "steam", "Steam carries D's saves to E, which uploads them; D plays on, and its sync is cut off when it has read that; the user of A gives them up",
     ["D plays", "Steam brings D's saves to E", "E syncs", "D plays", "D syncs, stopped after it read what is there", "A syncs", "A picks mine", "D syncs"]),
    (["asleep"], "steam", "Steam puts E's saves in while D sleeps, and the user of A gives those up; nobody could see it",
     ["E plays", "E syncs", "D syncs", "A syncs", "D plays, slept, and Steam put E's saves in meanwhile, which nobody saw", "A: the user goes back to l1", "A syncs", "D syncs"]),
    (["list"], "steam", "stays open, unless Steam's own list is looked at, too: the user of A had given up E's saves before the game began on D", OPEN),
    (["nolook"], "steam", "the same, seen on waking", [x.replace("which nobody saw", "seen on waking") for x in OPEN]),
    (["tops"], "steam", "E uploads twice; the user of A has seen only the first, and goes back to l1 without network; Steam puts the second in while D sleeps",
     ["E plays", "E syncs", "A syncs", "E plays", "E syncs", "D syncs", "A: the user goes back to l1, offline", "D plays, slept, and Steam put E's saves in meanwhile, which nobody saw",
      "A syncs, stopped after it uploaded", "D syncs"]),
    (["looked"], "steam", "Steam puts in what the user of A has given up, it is seen on waking, and by then cleared out of the cloud",
     ["D plays", "D syncs", "A syncs", "A: the user goes back to l1", "A syncs", "E syncs", "E plays, slept, and Steam put D's saves in meanwhile, seen on waking", "#1 is cleared out of the cloud", "E syncs"]),
    (["binned"], "oldsteam", "D's saves go by hand to O, which is on 1.1.1; its user goes back to l1 and deletes what is left of them beside the history",
     ["A plays", "A syncs", "D syncs", "D plays", "somebody copies D's saves to O by hand", "O: the user goes back to l1", "the user deletes #2 from beside the history", "D syncs"]),
    (["clear"], "oldhand", "the user of A takes the new game that was begun on O; somebody had put the old saves back on O by hand, and 1.1.1 uploads them as played on from it",
     ["A is put back on 1.1.1", "A is updated again", "A plays", "somebody copies O's saves to A by hand", "O plays anew, the saves were gone and nobody watches", "O syncs, stopped after it uploaded",
      "somebody copies A's saves to O by hand", "then A/O/B go on, the user picks 0"])]
for rules, world, what, steps in STORIES:
    print(what)
    for r in ["apart+cut" if "+cut" in rules[0] else "apart", *rules]:
        out = subprocess.run([sys.executable, os.path.join(here, "story.py"), r, world, *steps], capture_output=True, text=True).stdout.splitlines()
        i = max(i for i, l in enumerate(out) if any(l == s or l.startswith(s + " ->") for s in steps)); print(f"    {r + ':':11}{out[i]}" + ("" if "->" in out[i] else "\n               " + out[i + 1].strip()))
