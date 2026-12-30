#!/usr/bin/env python3
"""Goes through one story in apart.py, told by the names of its steps, and shows what everybody has after each: story.py rules world "step" "step" ..."""
import sys, os
rules, world, *story = sys.argv[1:]
sys.argv = ["apart.py", rules, "1", "1", world, "6"]
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), os.environ.get("MODEL", "apart.py"))).read().split("if __name__")[0])
PLAYS = 9; BACKS = 3; PUTS = 2; HANDS = 3; CLEARS = 3; BINS = 3
w = W(); s = lambda x: "{" + " ".join(sorted(x)) + "}"
for name in story:
    if name.startswith("then "):
        left, picks = name[5:].split(" go on, the user picks "); 
        import copy as _c
        class T(W): pass
        v = w.copy(); order = itertools.cycle(tuple(p if p == "mine" else int(p) for p in picks.split("/"))); L = left.split("/")
        try:
            for turn in range(3):
                for n in L:
                    if n not in v.old: look(v, n)
                    for x in sync(v, n): pass
                    a_ = v.d[n]["asked"]; p_ = None
                    if a_: p_ = next(order); [None for _ in answer(v, n, p_)]
                    print(f"      {n}: asked {a_} picks {p_}" if a_ else f"      {n}:", "has", s(v.d[n]["marks"]), "own", s(v.d[n]["own"]), "gone", s(v.d[n]["gone"]))
        except Bad as e: print("      ", e)
        [print(f"      #{i} on {l}: {s(c)} knows {s(k)} own {s(o)} gone {s(g)} before {None if v.x[i][0] is None else s(v.x[i][0])}") for i, (l, c, k, o, g) in sorted(v.v.items())]
        try: print(name, "->", finish(w, tuple(p if p == "mine" else int(p) for p in picks.split("/")), left.split("/")) or "fine")
        except Bad as e: print(name, "->", e)
        break
    found = [t for x, t in moves(w) if x == name]
    if not found: print("no such step:", name, "\n  there are:", [x for x, _ in moves(w) if "stopped" not in x]); break
    w = found[0]
    if isinstance(w, Bad): print(name, "->", w); break
    print(name); print("    " + "; ".join(f"{n} has {s(d['marks'])} knows {s(d['knows'])}{' asked ' + str(d['asked']) if d['asked'] else ''}" for n, d in w.d.items()))
if not isinstance(w, Bad): print("cloud:"); [print(f"    #{i} on {l}: {s(c)} knows {s(k)} own {s(o)} gone {s(g)} before {None if w.x[i][0] is None else s(w.x[i][0])} run {s(w.x[i][1])}") for i, (l, c, k, o, g) in sorted(w.v.items())]
