"""Walks the small model of the sync design on several machines at once: go.py <list> <part> <of> <workers>

Each line of the list is one run: "R rules world walks seed", "F ..." (no switches, 9 to 14 steps), "S ..." (a small game that comes back to its earlier saves by itself), "H ..." (many copies by hand), "L ..." (an ordinary game: something new nearly every time, now and then it comes back to its earlier saves), "T ..." (a small game with the switches, and with records lost on 1.1.1), "N ..." (as F, but whether somebody has had these contents before isn't looked at), "E rules world depth switches puts clears" (every
order of events), "D rules seeds" (thirty ordinary days), "U rules seeds" (three more ways of it), "P rules world seed from to" (some of the walks of an R), "G world seconds seed" (walks near the known stories, every rule in), "V rules seeds which" (ordinary days asleep, with one on 1.1.1). "M none|add|all seeds which" (ordinary days in which the others play and upload too). Settings of the model may stand behind each of them, as in "F apart steamlate 8000 81 CONFLICT=1". This part takes every <of>-th
line. What a run has found is printed the moment it is over, so that nothing is lost when the job ends early."""
import os, queue, subprocess, sys, threading, time
here = os.path.dirname(os.path.abspath(__file__)); part, of, workers = map(int, sys.argv[2:5]); say = threading.Lock(); q = queue.Queue()
for i, l in enumerate(x for x in open(sys.argv[1]) if x.strip()):
    if i % of == part and l[0] != "#": q.put(l.split())
def one(j):
    k, *a = j; env = dict(os.environ); sets = [x for x in a if "=" in x]; a = [x for x in a if "=" not in x]
    if k == "R": c = ["apart-random.py", *a]; f = f"apart-random-{a[0]}-{a[1]}-{a[3]}"
    if k == "F": c = ["apart-random.py", *a]; f = f"focus/{a[0]}-{a[1]}-{a[2]}-{a[3]}"; env.update(FOCUS="1", LONG="9 14")
    if k == "S": c = ["apart-random.py", *a]; f = f"small/{a[0]}-{a[1]}-{a[2]}-{a[3]}"; env.update(FOCUS="1", SMALL="1", LONG="12 18")
    if k == "H": c = ["apart-random.py", *a]; f = f"hands/{a[0]}-{a[1]}-{a[2]}-{a[3]}"; env.update(FOCUS="1", HANDS="5", LONG="10 15")
    if k == "T": c = ["apart-random.py", *a]; f = f"smallon/{a[0]}-{a[1]}-{a[2]}-{a[3]}"; env.update(SMALL="1", FORGET="2", LONG="22 26")
    if k == "L": c = ["apart-random.py", *a]; f = f"life/{a[0]}-{a[1]}-{a[2]}-{a[3]}"; env.update(FOCUS="1", SMALL="life", FORGET="1", LONG="16 24")
    if k == "N": c = ["apart-random.py", *a]; f = f"there/{a[0]}-{a[1]}-{a[2]}-{a[3]}"; env.update(THERE="", FOCUS="1", LONG="9 14")
    if k == "E": c = ["apart.py", a[0], a[2], "600", a[1], a[3], a[4], a[5]]; f = f"apart-{a[0]}-{a[1]}-{a[3]}-{a[4]}" + (f"-{a[5]}" if a[5] != "0" else "")
    if k == "D": c = ["days.py", *a]; f = f"days-{a[0]}"
    if k == "U": c = ["unseen.py", *a]; f = f"unseen-{a[0]}"
    if k == "B": c = ["apart-random.py", "apart", a[0], "800", "7"]; f = f"base800/apart-random-apart-{a[0]}-7"
    if k == "P": c = ["part.py", *a]; f = "apart-random-" + "-".join(a[:4])
    if k == "G": c = ["near.py", *a[:3]]; f = f"near/{a[0]}-{a[2]}"
    if k == "K": c = ["known-rules.py", *a[:2]]; f = f"known/{a[0]}-{a[1][:-3]}"
    if k == "V": c = ["slept111.py", *a[:2]]; f = f"slept111-{a[0]}-{a[2]}"; env.update(ONLY=a[2])
    if k == "M": c = ["more.py", a[1]]; f = f"more-{a[0]}-{a[2]}"; env.update(NEARSTEAM=a[0], ONLY=a[2])
    env.update(x.split("=", 1) for x in sets); f += "".join("-" + x.split("=")[0].lower() for x in sets if k != "G")
    r = subprocess.run(["pypy3", *c], cwd=here, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    with say: print(f"=== {f} {'failed' if r.returncode else 'fine'}\n{r.stdout.rstrip()}\n=== end", flush=True)
def work():
    while True:
        try: j = q.get_nowait()
        except queue.Empty: return
        one(j)
t0 = time.time(); ts = [threading.Thread(target=work) for _ in range(workers)]; [t.start() for t in ts]; [t.join() for t in ts]
print(f"=== all of part {part} of {of} in {time.time() - t0:.0f} s", flush=True)
