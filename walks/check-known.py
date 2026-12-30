"""check-known.py <model> <file> : every story with all rules in; says only what goes wrong. In one process per world, so that it takes seconds, not minutes."""
import sys, os, collections, subprocess
model, file = sys.argv[1:3]
if len(sys.argv) == 3:
    by = collections.defaultdict(list)
    for l in open(file):
        if l.strip() and l[0] != "#": r, w, s = l.rstrip("\n").split(" | "); by[w].append(l)
    ps = []; bad = n = 0
    import concurrent.futures as cf
    with cf.ThreadPoolExecutor(4) as p:
        for w, out in p.map(lambda w: (w, subprocess.run(["pypy3", __file__, model, file, w], capture_output=True, text=True)), by): print((out.stdout + out.stderr[-400:]).rstrip())
    sys.exit()
world = sys.argv[3]; sys.argv = ["apart.py", os.environ.get("RULE", "apart"), "1", "1", world, "6"]; exec(open(model).read().split("if __name__")[0])
PLAYS = 9; BACKS = 4; PUTS = 3; HANDS = 6; CLEARS = 4; BINS = 4; FORGET = 2; n = 0
for l in open(file):
    if not l.strip() or l[0] == "#" or l.split(" | ")[1] != world: continue
    r, _, s = l.rstrip("\n").split(" | "); n += 1; w = W(); said = None
    for name in [x.strip() for x in s.split(";") if x.strip()]:
        t = next((t for x, t in moves(w) if x == name), None)
        if t is None: said = f"no such step: {name}"; break
        if isinstance(t, Bad): said = f"at '{name}': {t}"; break
        w = t
    if not said:
        for left in list(LEFT) + list(NAMES):
            for picks in (("mine",), (0,), ("mine", 0), (0, "mine")):
                try: out = finish(w, picks, tuple(left))
                except Bad as e: out = [str(e)]
                if out and not said: said = f"{out[0]} ({'/'.join(left)} go on, picks {'/'.join(map(str, picks))})"
    if said: print(f"  {r}, {world}: {said[:260]} | {s[:200]}")
print(f"{world}: {n} stories")
