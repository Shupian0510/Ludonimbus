"""Some of the walks of apart-random.py: part.py rules world seed from to"""
import sys, os
rules, world, seed, a_, b_ = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), int(sys.argv[5])
src = open("apart-random.py").read(); assert src.count("for k in range(walks):") == 1
src = src.replace("for k in range(walks):", f"for k in range({a_}, {b_}):")
sys.argv = ["apart-random.py", rules, world, str(b_ - a_), seed]; __file__ = os.path.abspath("apart-random.py")
exec(src)
