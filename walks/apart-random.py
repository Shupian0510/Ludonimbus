#!/usr/bin/env python3
"""apart.py walked at random, further than every order can be gone through: 16 to 18 things in a row and up to six switches.
After every step some of the devices, picked anew each time, go on as usual, and the same things are checked.

  apart-random.py [rules] [world] [walks] [seed]"""
import sys, os, random, time, collections
a = lambda i, d: type(d)(sys.argv[i]) if len(sys.argv) > i else d
rules, world, walks, seed = a(1, "apart"), a(2, "group"), a(3, 1000), a(4, 1)
sys.argv = ["apart.py", rules, "1", "1", world, "6"]
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), os.environ.get("MODEL", "apart.py"))).read().split("if __name__")[0])
PLAYS = 9; BACKS = 3; PUTS = 2; HANDS = 2; CLEARS = 3; BINS = 2
FORGET = int(os.environ.get("FORGET", "1"))                       # how often a game is removed on 1.1.1 and added again: it has no record then
WEIGHT = {"come back": 0, "turns on": 4, "turns it off": 3, "nobody watches": 2, "slept": 3, "cleared": 1, "plays": 5, "goes on": 5, "looks at": 1, "picks": 6, "syncs": 5, "goes back": 2, "brings": 4, "taken over": 2, "put back on": 1, "copies": 1, "updated again": 3, "deletes": 1, "removed and added": 2, "given back": 1}
if os.environ.get("FOCUS"):                                      # no switches: what is given up, and saves carried by hand
    WEIGHT.update({"turns on": 0, "turns it off": 0, "copies": 4, "goes back": 5, "plays": 6, "picks": 9, "put back on": 2, "goes on": 0}); PLAYS = 6; HANDS = int(os.environ.get("HANDS", "2")); BACKS = 3
if SMALL: HANDS = 12; PLAYS = 4; WEIGHT.update({"plays": 2, "copies": 2, "come back": 14, "goes back": 2, "syncs": 8, "nobody watches": 1, "removed and added": int(os.environ.get("REMOVES", "2"))})      # a game whose saves are one of a few kinds only: it comes back to them again and again
if SMALL == "life": HANDS = 8; PLAYS = 9; WEIGHT.update({"plays": 5, "copies": 3, "come back": 7, "goes back": 3, "syncs": 9, "nobody watches": 2, "removed and added": 1})      # an ordinary game: something new nearly every time, now and then a setting that is changed back, one put back from the list, old saves put there by hand
bad_ = collections.OrderedDict(); ends = made = clicks = 0; t0 = time.time()
each = []
for k in range(walks):
    q0 = ASKED[0]
    w = W(); path = (); r = random.Random(f"{seed} {k}")            # each walk by itself: a change of the rules changes only the walks it touches
    for _ in range(r.randint(*map(int, os.environ.get("LONG", "16 18").split()))):
        # First the kind of step, else the many ways to stop halfway would crowd out the rest.
        kinds = collections.defaultdict(list)
        for name, t in moves(w): kinds[next(x for x in WEIGHT if x in name), "stopped" in name].append((name, t))
        ks = [x for x in kinds if WEIGHT[x[0]]]; name, t = r.choice(kinds[r.choices(ks, [WEIGHT[x[0]] * (.6 if x[1] else 1) for x in ks])[0]]); path += (name,); made += 1
        if isinstance(t, Bad): x = bad_.setdefault(kind(str(t)), [0, path, str(t), []]); x[0] += 1; x[3].append(k); break
        w = t; w.late = 0 if r.random() < .3 else w.late
        left = [n for n in NAMES if r.random() < .7] or [r.choice(NAMES)]; picks = r.choice((("mine",), (0,), ("mine", 0))); ends += 1
        try: out = finish(w, picks, left)
        except Bad as e: out = [str(e)]
        if out: x = bad_.setdefault(kind(out[0]), [0, path + (f"then {'/'.join(left)} go on, the user picks {'/'.join(map(str, picks))}",), out[0], []]); x[0] += 1; x[3].append(k); break
    clicks += len(w.done); each.append(ASKED[0] - q0)
print(f"{rules}, {world}, seed {seed}: {walks} walks, {made} steps, {clicks / walks:.1f} switches in one, {ends} endings, {time.time() - t0:.0f} s, kinds of trouble: {len(bad_)}, {told()}{', waited and went up beside the same contents: ' + str(DUPS) if DUP else ''}, came back and wasn't asked: {FALSE[0]}, of them never had: {FALSE[1]}, only by hand: {FALSE[2]}, lines read at a sync in the end: {LISTS[0] / max(LISTS[1], 1):.2f}")
for what, (c, p, e, k) in bad_.items(): print(f"  {c:6} x {e}  (walk {k[0]})\n           " + "\n           ".join(p) + (f"\n        the others: walks {', '.join(map(str, k[1:20]))}" if k[1:] else ""))

if os.environ.get("EACH"): open(os.environ["EACH"], "w").write("\n".join(map(str, each)))
