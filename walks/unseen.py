#!/usr/bin/env python3
"""days.py, three more ways: two devices that Steam keeps, and half of the sessions are played while no program of ours is there. unseen.py [rules] [seeds]"""
import os, sys
sys.argv = [sys.argv[0], *(sys.argv[1:] or ["apart"])]
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "days.py")).read().split("only = sys.argv[3]")[0])
def carried2(s, offline=0.0, each=False, unseen=0.5):
    best = None
    for _ in range(DAYS):
        for n in "DE":
            for _ in range(1 if each else s.r.choice([0, 1, 1, 2])):
                if best and best != n: s.brings(best, n)
                off = s.r.random() < offline
                if not off: s.sync(n)
                if s.r.random() < unseen: s.n["plays"] += 1; s.do(f"{n} plays, unseen")
                else: s.play(n)
                best = n
                if not off or s.r.random() < .7: s.sync(n)
                if each: s.sync("A")
        if not each: s.sync("A")
MORE = [("two that Steam keeps, by turns, half of the sessions aren't watched, and a third is looked at every day", lambda s: carried2(s)),
        ("the same, and in 4 of 10 sessions the cloud isn't reached", lambda s: carried2(s, .4)), ("the same, and the third is looked at after every session", lambda s: carried2(s, .4, True))]
for what, go in MORE:
    all_ = []
    for seed in range(seeds): s = Life("steam", seed); go(s); all_.append(s.n)
    m = lambda k: sum(n[k] for n in all_) / len(all_)
    print(f"{rules}: {what}: {m('plays'):.0f} sessions, asked too often {m('more'):.1f}, asked with a reason {m('needed'):.1f}, saves replaced without asking or claims that aren't so {m('bad'):.1f}", flush=True)
