#!/usr/bin/env python3
"""days.py, with a device on 1.1.1 among them: two that Steam keeps sleep in the middle of every session, and nobody sees on waking. slept111.py [rules] [seeds]"""
import os, sys
sys.argv = [sys.argv[0], *(sys.argv[1:] or ["apart"])]
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "days.py")).read().split("only = sys.argv[3]")[0])
def turns(s, offline=0.4, looks="A", plays="", old=""):
    """looks: who is looked at after every session. plays: who else plays once a day, on what it has then. old: this one of the two is on 1.1.1 too."""
    if old: s.w.old |= {old}; s.w.d[old].update(at=s.g["old_fields"](s.w, old))
    best = None
    for _ in range(DAYS):
        for n in "DE":
            if best and best != n: s.brings(best, n)
            off = s.r.random() < offline
            if not off: s.sync(n)
            if n in s.w.old: s.play(n)
            else: s.play(n, sleeps=os.environ.get("SLEEPS", "1") == "1")
            best = n
            if not off or s.r.random() < .7: s.sync(n)
            for m in looks: s.sync(m)
        for m in plays: s.sync(m); s.play(m); s.sync(m)
WAYS_ = [("two that Steam keeps, by turns, asleep in every session, 4 of 10 without network, a third (new) is looked at after each", "steam", lambda s: turns(s)),
         ("the same, the third is on 1.1.1", "steamold", lambda s: turns(s, looks="O")),
         ("the same, both a new one and one on 1.1.1 are looked at", "steamold", lambda s: turns(s, looks="AO")),
         ("the same, and the one on 1.1.1 is played once a day too", "steamold", lambda s: turns(s, looks="A", plays="O")),
         ("the same with network all the time, and the one on 1.1.1 is played once a day too", "steamold", lambda s: turns(s, 0, looks="A", plays="O")),
         ("the same, and the third (new) is played once a day too", "steam", lambda s: turns(s, looks="A", plays="A")),
         ("one of the two is on 1.1.1, the third (new) is looked at after each", "steam", lambda s: turns(s, old="E"))]
if os.environ.get("ONLY"): WAYS_ = [WAYS_[int(i)] for i in os.environ["ONLY"].split()]
for what, world, go in WAYS_:
    all_ = []
    for seed in range(seeds): s = Life(world, seed); go(s); all_.append(s.n)
    m = lambda k: sum(n[k] for n in all_) / len(all_)
    print(f"{rules}: {what}: {m('plays'):.0f} sessions, asked too often {m('more'):.1f}, asked with a reason {m('needed'):.1f}, saves replaced without asking or claims that aren't so {m('bad'):.1f}" + "".join(f"  ({n['what']})" for n in all_[:1] if "what" in n), flush=True)
