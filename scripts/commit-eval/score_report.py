"""Unblinds scores.json with blind-key.json. A rejected model answer shows the
rule-based message instead, so it gets the score of the current rules."""
import glob, json, os
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
key = json.load(open(os.path.join(HERE, "blind-key.json"), encoding="utf-8"))
scores = json.load(open(os.path.join(HERE, "scores.json"), encoding="utf-8"))
rows = [json.loads(l) for f in glob.glob(os.path.join(HERE, "llm-*.jsonl")) for l in open(f, encoding="utf-8")]
rows += [dict(json.loads(l), model="qwen/qwen3.5-0.8b") for l in open(os.path.join(HERE, "old", "llm-qwen08-v1.jsonl"), encoding="utf-8")
         if json.loads(l)["mode"] == "diff"]
valid = {(f"{r['repo']}/{r['commit']}", f"{r['model'].split('/')[-1]}:{r['mode']}"): r["valid"] for r in rows}

total, dist = defaultdict(int), defaultdict(lambda: [0, 0, 0])
for commit, letters in key.items():
    s = scores[commit]
    for src, letter in letters.items():
        v = s[letters["rules"]] if src != "rules" and not valid.get((commit, src), True) else s[letter]
        total[src] += v
        dist[src][v] += 1
n = len(key)
print(f"{'source':26} {'score':>6} {'avg':>5}  {'2=good':>6} {'1=vague':>7} {'0=wrong':>7}")
for src in sorted(total, key=lambda s: -total[s]):
    d = dist[src]
    print(f"{src:26} {total[src]:6} {total[src]/n:5.2f}  {d[2]:6} {d[1]:7} {d[0]:7}")
