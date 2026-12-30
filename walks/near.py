"""near.py <world> <seconds> <seed> : every rule is in. Walks near the stories that are known (what goes wrong without each rule, and what earlier searches found): steps left out, put in or
taken instead, two stories one after the other, and then every one goes on. Whatever goes wrong is printed, shortened. This is the hardest test of all rules together: plain random walks
seldom get that far."""
import sys, os, random, time, collections, re
world, secs, seed = sys.argv[1], float(sys.argv[2]), int(sys.argv[3]); here_ = os.path.dirname(os.path.abspath(__file__))
sys.argv = ["apart.py", "apart", "1", "1", world, "6"]; exec(open(os.environ.get("MODEL", os.path.join(here_, "apart.py"))).read().split("if __name__")[0])
PLAYS = 6; BACKS = 3; PUTS = 0; HANDS = 5; CLEARS = 0; BINS = 0
W8 = {"turns on": 0, "turns it off": 0, "nobody watches": 1, "slept": 1, "cleared": 0, "plays": 6, "goes on": 0, "looks at": 0, "picks": 9, "syncs": 7, "goes back": 5, "brings": 5, "taken over": 4, "put back on": 0, "copies": 8, "updated again": 0, "deletes": 0}
for k_ in os.environ.get("KINDS", "").split(","):
    if "=" in k_: a_, b_ = k_.split("="); W8[a_] = float(b_)
BINS = 2 if W8["deletes"] else 0; CLEARS = 2 if W8["cleared"] else 0; PUTS = 1 if W8["put back on"] else 0
STOP_ = float(os.environ.get("STOP", "0.05")); LO, HI = map(int, os.environ.get("LONG", "6 11").split())
def ends(w, r=None, n=3):
    """The first trouble in some ways of going on."""
    all_ = [(l, p) for l in list(LEFT) + list(NAMES) for p in (("mine",), (0,), ("mine", 0))]
    for l, p in (r.sample(all_, min(n, len(all_))) if r else all_):
        try: out = finish(w, p, tuple(l))
        except Bad as e: out = [str(e)]
        if out: return kind(out[0]), f"then {'/'.join(l)} go on, the user picks {'/'.join(map(str, p))}"
    return None
def play(steps):
    w = W()
    for s_ in steps:
        t = [t for x, t in moves(w) if x == s_]
        if not t: return None
        if isinstance(t[0], Bad): return kind(str(t[0])), "at once"
        w = t[0]
    return ends(w)
STORIES = []
for f in os.environ.get("NEAR", os.path.join(here_, "known.txt")).split(","):
    for l in open(f):
        if l.strip() and l[0] != "#": STORIES.append([x.strip() for x in l.split(" | ")[2].split(";") if x.strip()])
who = lambda x: set(re.findall(r"(?:^|with |copies |brings |to )([A-Z])(?=[:' ]|$)", x))
here = [s for s in STORIES if all(who(x) <= set(NAMES) for x in s)] or STORIES
IN, OUT = map(float, os.environ.get("EDIT", "0.25 0.12").split()); PLAYS = 7; HANDS = 7; BACKS = 3; PICKS = 6
W8.update({"given back": 1.5, "looks at": 0.5, "slept": 3, "nobody watches": 2})
if os.environ.get("MIXED"): W8.update({"put back on": 1, "updated again": 2, "removed and added": 1, "deletes": 1, "cleared": 0.5}); PUTS = 2; FORGET = 1; BINS = 2; CLEARS = 2      # a device that goes back and forth between the versions, and what a user clears away
if SMALL: W8["come back"] = 6
r = random.Random(seed); t0 = time.time(); n = 0; seen = {}
def any_step(w):
    kinds = collections.defaultdict(list)
    for name, t in moves(w):
        k = next((x for x in W8 if x in name), None)
        if k and W8[k]: kinds[k, "stopped" in name].append((name, t))
    if not kinds: return None
    ks = list(kinds); return r.choice(kinds[r.choices(ks, [W8[k[0]] * (STOP_ if k[1] else 1) for k in ks])[0]])
while time.time() - t0 < secs:
    w = W(); path = []; n += 1; hit = None; todo = list(r.choice(here))
    if r.random() < 0.3: other = r.choice(here); todo = todo[:r.randint(1, len(todo))] + other[r.randint(0, len(other) - 1):]
    top = len(todo) + 6
    while todo or r.random() < 0.4:
        x = r.random(); step = None
        if todo and x < OUT: todo.pop(0); continue
        if todo and x > OUT + IN:
            s_ = todo.pop(0); all_ = [(a, t) for a, t in moves(w)]; step = next(((a, t) for a, t in all_ if a == s_), None)
            if step is None:
                like = [(a, t) for a, t in all_ if a.split(" ")[:3] == s_.split(" ")[:3] and "stopped" not in a]; step = r.choice(like) if like else None
            if step is None: continue
        else: step = any_step(w)
        if step is None: break
        path.append(step[0])
        if isinstance(step[1], Bad): hit = kind(str(step[1])); break
        w = step[1]
        if len(path) > top: break
    if not hit: e = ends(w, r, 5); hit = e and e[0]
    if hit:
        again = True
        while again:
            again = False
            for i in range(len(path)):
                q = path[:i] + path[i + 1:]; x = q and play(q)
                if x and x[0] == hit: path = q; again = True; break
        k = (hit, tuple(re.sub(r"[A-Z](?=[:' ])", "?", x) for x in path))
        if k not in seen: seen[k] = path; print(f"TROUBLE {world}: {play(path)} | " + "; ".join(path), flush=True)
print(f"{world} {seed}: {n} walks near {len(here)} stories, {time.time() - t0:.0f} s, {len(seen)} kinds of trouble", flush=True)
