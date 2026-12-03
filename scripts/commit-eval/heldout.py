"""Held-out check of old vs new rules: 5 random commits per repo that were not
among the 40 sampled for the model comparison. Writes heldout.md (blind, two
candidates shuffled under A/B) and heldout-key.json. Also prints how many of all
160 messages changed.
python heldout.py"""
import glob, json, os, random

HERE = os.path.dirname(os.path.abspath(__file__))
random.seed(2026)
load = lambda f: {r["commit"]: r for r in map(json.loads, open(f, encoding="utf-8"))}
sampled = {(r["repo"], r["commit"]) for f in glob.glob(os.path.join(HERE, "llm-*.jsonl")) for r in map(json.loads, open(f, encoding="utf-8"))}

md, key, changed, total = [], {}, 0, 0
for f in sorted(glob.glob(os.path.join(HERE, "eval-*.jsonl"))):
    new = load(f)
    old = load(os.path.join(HERE, "old", "eval-before", os.path.basename(f)))
    for c in new:
        total += 1
        changed += old[c]["rules"] != new[c]["rules"]
    # Only where the message changed: elsewhere old and new are the same text.
    pool = [c for c in new if (new[c]["repo"], c) not in sampled and old[c]["rules"] != new[c]["rules"]]
    for c in pool:
        r = new[c]
        cands = {"old": old[c]["rules"], "new": r["rules"]}
        texts = sorted(set(cands.values()))
        random.shuffle(texts)
        letters = {t: chr(65 + i) for i, t in enumerate(texts)}
        key[f"{r['repo']}/{c}"] = {s: letters[t] for s, t in cands.items()}
        diff = "\n".join(l for l in r["diff"].splitlines() if l[:1] in "+-" and not l.startswith(("+++", "---")))[:1500]
        md.append(f"## {r['repo']}/{c}\nREAL: {r['real']}\n\nDIFF (excerpt):\n```\n{diff}\n```\n")
        md += [f"{letters[t]}. {t}" for t in texts] + [""]
open(os.path.join(HERE, "heldout.md"), "w", encoding="utf-8").write("\n".join(md))
json.dump(key, open(os.path.join(HERE, "heldout-key.json"), "w", encoding="utf-8"), indent=1)
print(f"{changed}/{total} rule messages changed; {len(key)} held-out commits, {sum(len(set(v.values())) > 1 for v in key.values())} differ")
