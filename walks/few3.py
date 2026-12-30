"""few3.py <folder of the model> [days]: a small game played by turns on a device nobody watches (A) and on one with 1.1.1 (O). How often A asks, on which days.
A's user goes on with what is in hand each time. kept: how many versions stay in the cloud. START_= (empty): what is replaced may be there for the first time."""
import sys, os, random
folder = sys.argv[1]; days = int(sys.argv[2]) if len(sys.argv) > 2 else 28; os.chdir(folder); g0 = open("apart.py", encoding="utf-8").read().split("if __name__")[0]
def model():
    sys.argv = ["apart.py", "apart", "1", "1", "oldhand", "0"]; g = {}; exec(g0, g); g["PLAYS"] = 10 ** 9; g["HANDS"] = 10 ** 9; g["CLEARS"] = 10 ** 9; g["BINS"] = 0; return g
def go(kinds, who, seed=None, kept=None, lost=()):
    g = model(); w = g["W"](); asked = {"A": [], "O": []}; bad = []; r = random.Random(seed)
    def do(w, name):
        t = next((t for x, t in g["moves"](w) if x == name), None)
        if t is None: raise SystemExit(f"no such move: {name}")
        if isinstance(t, Exception): bad.append(str(t)); return w
        return t
    def back(w, n, marks):
        v = next(v for i, v in sorted(w.v.items()) if v[1] == marks) if any(v[1] == marks for v in w.v.values()) else old[marks]; keep = w.d["B"]; t = w.copy(); t.d["B"] = dict(keep, marks=v[1], own=v[3], gone=v[4], was=None)
        if t.d[n]["marks"] == marks: return w
        t = do(t, f"somebody copies B's saves to {n} by hand"); t.d["B"] = keep; t.truly = t.truly | {marks}; return t
    def sync(w, n, day):
        for _ in range(6):
            try:
                for _ in g["sync"](w, n): pass
                if not w.d[n]["asked"]: return
                asked[n].append(day)
                for _ in g["answer"](w, n, "mine"): pass
            except g["Bad"] as e: bad.append(str(e)); return
    had = [w.d["A"]["marks"]]; old = {}; turn = 0
    for day in range(1, days + 1):
        n = who(day, r); sync(w, n, day)
        if day in lost: w.d["O"]["at"] = (-2, frozenset())
        pick = r.randrange(kinds - 1) if seed is not None else None      # at random any of them comes next, seen before or not
        if len(had) < kinds and (pick is None or pick >= len(had) - 1): w = do(w, "O plays" if n == "O" else "A plays, and nobody watches"); had.append(w.d[n]["marks"]); turn = len(had) - 1
        else: turn = (turn + 1) % kinds if seed is None else r.choice([k for k in range(len(had)) if had[k] != w.d[n]["marks"]]); w = back(w, n, had[turn])
        sync(w, n, day)
        old.update({v[1]: v for v in w.v.values()})
        while kept and len(w.v) > kept:
            i = min(w.v); 
            if i in w.heads({"l1"}): break
            del w.v[i]; del w.x[i]
    return asked, bad, g
SEEDS = range(1, 25)
print(f"{os.environ.get('WAY', 'from')}: questions in {days} days on A, the saves of the game are one of 2, 3, 5 kinds")
ONLY = os.environ.get("ONLY", "")
for what, who in (("by turns", lambda d, r: "AO"[d % 2]), ("three days O, one day A", lambda d, r: "O" if d % 4 else "A"), ("three days A, one day O", lambda d, r: "A" if d % 4 else "O"), ("at random", lambda d, r: r.choice("AO")), ("only A", lambda d, r: "A"), ("only A, at random", lambda d, r: "A")):
    if ONLY and ONLY not in what: continue
    for kept in ((None,) if ONLY else (None, 10)):
        row = []
        for kinds in (2, 3, 5):
            if "at random" in what: x = [go(kinds, who, s, kept) for s in SEEDS]; row.append(f"{sum(len(a['A']) for a, b, g in x) / len(x):.1f}{' ' + b[0][:80] if (b := sum((b for a, b, g in x), [])) else ''}")
            else: a, b, g = go(kinds, who, None, kept); row.append(f"{len(a['A'])} {a['A'] if len(a['A']) < 7 else ''}{b[:1] or ''}")
        print(f"  {what}, {'all kept' if not kept else f'{kept} kept'}: " + " | ".join(row))
