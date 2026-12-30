#!/usr/bin/env python3
"""How often somebody is asked in 30 days of ordinary use, with the rules of apart.py. A question is needed when both sides hold progress that the
other hasn't and nobody has given up yet; else it is one too many.

  days.py [rules] [seeds] [world, or all of them]"""
import sys, os, random
rules, seeds = (sys.argv[1] if len(sys.argv) > 1 else "apart"), int(sys.argv[2]) if len(sys.argv) > 2 else 3
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "apart.py")).read().split("if __name__")[0]
DAYS = 30
def model(world):
    sys.argv = ["apart.py", rules, "1", "1", world, "0"]; g = {}; exec(src, g); g["PLAYS"] = 10 ** 9; g["HANDS"] = 10 ** 9; return g

class Life:
    def __init__(s, world, seed): s.g = model(world); s.w = s.g["W"](); s.r = random.Random(seed); s.n = dict(more=0, needed=0, plays=0, bad=0)
    def do(s, name):
        t = next(t for x, t in s.g["moves"](s.w) if x == name)
        if isinstance(t, Exception): s.n["bad"] += 1; return
        s.w = t
    def play(s, n, seen=True, sleeps=False): s.n["plays"] += 1; s.do(f"{n} plays" + (", and slept in between" if sleeps else "" if seen else ", and nobody watches"))
    def sync(s, n, answers=True):
        """And whatever is asked is answered: what goes on from the other, else what was played last."""
        g, last = s.g, lambda m: max((int(x.strip("~")[1:]) for x in m if x[1:].strip("~").isdigit() and x[0] != "l"), default=0)
        for _ in range(6):
            try:
                for _ in g["sync"](s.w, n): pass
                d = s.w.d[n]
                if not d["asked"] or not answers: return
                have, told = d["marks"], g["told_of"](s.w, d["marks"], d["own"], d["gone"]); theirs = [s.w.v[i] for i in d["asked"]]
                over = [i for i, v in enumerate(theirs) if d["own"] <= g["told_of"](s.w, v[1], v[3], v[4])]; under = all(v[3] <= told for v in theirs)
                s.n["more" if over or under else "needed"] += 1
                pick = "mine" if under else max(over, key=lambda i: last(theirs[i][1])) if over else "mine" if last(have) > max(last(v[1]) for v in theirs) else max(range(len(theirs)), key=lambda i: last(theirs[i][1]))
                for _ in g["answer"](s.w, n, pick): pass
            except g["Bad"] as e: s.n["bad"] += 1; s.n.setdefault("what", str(e)); return
    def brings(s, a, b):
        if s.w.d[a]["marks"] != s.w.d[b]["marks"]: s.do(f"Steam brings {a}'s saves to {b}")
    def copies(s, a, b):
        if s.w.d[a]["marks"] != s.w.d[b]["marks"]: s.do(f"somebody copies {a}'s saves to {b} by hand")

def out_and_home(s, deck="B", seen=True, sleeps=False):
    """In the evening the deck only syncs in the background, which asks nobody: the pc does, the next time it is looked at."""
    s.play(deck, seen, sleeps); s.sync("A"); s.play("A"); s.sync("A")
    for _ in range(DAYS): s.play(deck, seen, sleeps); s.sync(deck, False); s.sync("A")
def often(s, seen=True):
    for _ in range(DAYS):
        for n in "AB":
            for _ in range(s.r.choice([0, 1, 1, 2])):
                off = s.r.random() < .4
                if not off: s.sync(n)
                s.play(n, seen or s.r.random() < .5)
                if not off or s.r.random() < .7: s.sync(n)
def carried(s, offline=0.0, sleeps=False, looks=True, each=False):
    """looks: the one that Steam keeps reads what is in the cloud before each session too, not only after it. each: the third is looked at, and what
    it asks is answered, after every session, not once a day."""
    best = None
    for _ in range(DAYS):
        for n in "DE":
            for _ in range(1 if each else s.r.choice([0, 1, 1, 2])):
                if best and best != n: s.brings(best, n)
                off = s.r.random() < offline
                if looks and not off: s.sync(n)
                s.play(n, sleeps=sleeps); best = n
                if not off or s.r.random() < .7: s.sync(n)
                if each: s.sync("A")
        if not each: s.sync("A")
def card(s, offline=0.0):
    """One card with the saves on it goes back and forth between two devices, and a third is looked at."""
    best = None
    for _ in range(DAYS):
        for n in "BC":
            if best and best != n: s.copies(best, n)
            if s.r.random() >= offline: s.sync(n)
            s.play(n); best = n
            if s.r.random() >= offline: s.sync(n)
        s.sync("A")
WAYS = [("the deck is played away from home only and syncs in the evening, the pc is looked at", "hand", out_and_home),
        ("the same, and nobody watches", "hand", lambda s: out_and_home(s, "B", False)),
        ("the same, and Steam keeps the saves on the deck", "steam", lambda s: out_and_home(s, "D")),
        ("the same, and it sleeps in the middle of every session", "steam", lambda s: out_and_home(s, "D", sleeps=True)),
        ("two that Ludonimbus syncs, played by turns, 4 of 10 sessions without network", "hand", often),
        ("the same, and half of the sessions aren't watched", "hand", lambda s: often(s, False)),
        ("two that Steam keeps, by turns, and a third is looked at every day", "steam", carried),
        ("the same, and they sleep in the middle of every session", "steam", lambda s: carried(s, sleeps=True)),
        ("two that Steam keeps, by turns, and in 4 of 10 sessions the cloud isn't reached", "steam", lambda s: carried(s, .4)),
        ("the same, and they sleep in the middle of every session", "steam", lambda s: carried(s, .4, True)),
        ("two that Steam keeps, by turns, 4 of 10 sessions without network, and the third is looked at after every session", "steam", lambda s: carried(s, .4, each=True)),
        ("the same, and they sleep in the middle of every session", "steam", lambda s: carried(s, .4, True, each=True)),
        ("the same as the last but one, and what is in the cloud is only noted after a session", "steam", lambda s: carried(s, .4, looks=False, each=True)),
        ("one card goes back and forth between two devices", "hand", card),
        ("the same, and 4 of 10 times without network", "hand", lambda s: card(s, .4))]
only = sys.argv[3] if len(sys.argv) > 3 else ""
for what, world, go in [x for x in WAYS if only in ("", x[1])]:
    all_ = []
    for seed in range(seeds): s = Life(world, seed); go(s); all_.append(s.n)
    m = lambda k: sum(n[k] for n in all_) / len(all_)
    print(f"{rules}: {what}: {m('plays'):.0f} sessions, asked too often {m('more'):.1f}, asked with a reason {m('needed'):.1f}, saves replaced without asking or claims that aren't so {m('bad'):.1f}" + "".join(f"  ({n['what']})" for n in all_[:1] if "what" in n), flush=True)
