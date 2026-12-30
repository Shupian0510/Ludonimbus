"""known-rules.py <rule> <model> : one rule left out ("apart": none), every known story walked again, set by set: prints the stories that go wrong. Env: CONFLICT ANEW DEATHS FORGET ONEBY"""
import os, subprocess, sys
here = os.path.dirname(os.path.abspath(__file__)); rule, model = sys.argv[1:3]; known = os.path.join(here, "known.txt"); worlds = sorted({l.split(" | ")[1] for l in open(known) if l.strip() and l[0] != "#"}); n = bad = 0
for w in worlds:
    r = subprocess.run(["pypy3", os.path.join(here, "check-known.py"), os.path.join(here, model), known, w], env=dict(os.environ, RULE=rule), capture_output=True, text=True); assert not r.returncode, r.stderr[-800:]
    for l in r.stdout.rstrip("\n").split("\n"):
        if l.startswith("  ") and "no such step" not in l: bad += 1; print(l)
        if l.endswith(" stories"): n += int(l.split()[-2])
print(f"{rule} left out, {n} stories, wrong {bad}")
