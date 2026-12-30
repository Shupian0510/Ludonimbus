#!/usr/bin/env python3
"""Ordinary months in which the devices that Steam does NOT keep play and upload too, next to one or two of Steam's that sleep in every session: does it cost questions to count what THEY have
uploaded as something Steam may have put in? more.py [seeds] ; NEARSTEAM=none (only what was newest), add (only devices of Steam's), all (whoever's)"""
import os, sys
seeds = sys.argv[1] if len(sys.argv) > 1 else "3"; sys.argv = ["days.py", "apart", seeds]
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "days.py")).read().split("only = sys.argv[3]")[0])
def house(s, steam="D", others="A", every=1, offline=0.0, looks=""):
    """Those of Steam's play each day and sleep; the others play every so many days, on what they have when they have been looked at."""
    best = None
    for day in range(DAYS):
        for n in steam:
            if best and best != n and best in "DE": s.brings(best, n)
            off = s.r.random() < offline
            if not off: s.sync(n)
            s.play(n, sleeps=True); best = n
            if not off or s.r.random() < .7: s.sync(n)
            for m in looks: s.sync(m)
        for k, m in enumerate(others):
            if (day + k) % every == 0: s.sync(m); s.play(m); s.sync(m)
WAYS_ = [("one of Steam's and a pc, both every day", "steam", lambda s: house(s)), ("the same, 4 of 10 without network", "steam", lambda s: house(s, offline=.4)), ("the pc only every third day", "steam", lambda s: house(s, every=3)), ("the same, 4 of 10 without network", "steam", lambda s: house(s, every=3, offline=.4)),
         ("two of Steam's by turns, a pc once a week", "steam", lambda s: house(s, "DE", every=7)), ("the same, 4 of 10 without network, the pc looked at after each", "steam", lambda s: house(s, "DE", every=7, offline=.4, looks="A")),
         ("one of Steam's, and two pcs by turns", "steam2", lambda s: house(s, "D", "AB", every=2)), ("the same, 4 of 10 without network", "steam2", lambda s: house(s, "D", "AB", every=2, offline=.4)), ("two of Steam's and two pcs, everybody every day", "steam2", lambda s: house(s, "DE", "AB", offline=.4))]
if os.environ.get("ONLY"): WAYS_ = [WAYS_[int(i)] for i in os.environ["ONLY"].split()]
for what, world, go in WAYS_:
    all_ = []
    for seed in range(seeds if isinstance(seeds, int) else int(seeds)): s = Life(world, seed); go(s); all_.append(s.n)
    m = lambda k: sum(n[k] for n in all_) / len(all_)
    print(f"{os.environ.get('NEARSTEAM', 'add') or 'none'}: {what}: {m('plays'):.0f} sessions, asked too often {m('more'):.1f}, asked with a reason {m('needed'):.1f}, wrong {m('bad'):.1f}" + "".join(f"  ({n['what']})" for n in all_[:1] if "what" in n), flush=True)
