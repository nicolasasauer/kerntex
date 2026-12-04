"""Blind rating sheet: per commit the real message, the facts and the diff
excerpt, then all candidate messages shuffled under letters. The key
(letter → source) goes to a separate file, so the rater doesn't see which
message came from the rules or which model.

python make_blind.py → blind.md, blind-key.json
Scores go into scores.json: {"<repo>/<commit>": {"A": 2, "B": 0, ...}}
2 = correct and specific, 1 = correct but vague, 0 = wrong or misleading.
"""
import glob, json, os, random

HERE = os.path.dirname(os.path.abspath(__file__))
random.seed(26)
rows = [json.loads(l) for f in sorted(glob.glob(os.path.join(HERE, "llm-*.jsonl"))) for l in open(f, encoding="utf-8")]
rows += [dict(json.loads(l), model="qwen/qwen3.5-0.8b") for l in open(os.path.join(HERE, "old", "llm-qwen08-v1.jsonl"), encoding="utf-8")
         if json.loads(l)["mode"] == "diff"]
corpus = {(r["repo"], r["commit"]): r for f in glob.glob(os.path.join(HERE, "eval-*.jsonl")) for r in map(json.loads, open(f, encoding="utf-8"))}

by = {}
for r in rows:
    by.setdefault((r["repo"], r["commit"]), []).append(r)

md, key = [], {}
for (repo, commit), rs in sorted(by.items()):
    c = corpus[(repo, commit)]
    cands = {"rules": c["rules"]}
    for r in rs:
        cands[f"{r['model'].split('/')[-1]}:{r['mode']}"] = r["final"] if r["valid"] else f"(rejected → rules) {r['rules']}"
    # Identical texts get one letter, so they get one score.
    texts = sorted(set(cands.values()))
    random.shuffle(texts)
    letters = {t: chr(65 + i) for i, t in enumerate(texts)}
    key[f"{repo}/{commit}"] = {src: letters[t] for src, t in cands.items()}
    diff = "\n".join(l for l in c["diff"].splitlines() if l[:1] in "+-" and not l.startswith(("+++", "---")))[:1500]
    md.append(f"## {repo}/{commit}\nREAL: {c['real']}\n\nFACTS:\n" + "\n".join(f"- {f}" for f in c["facts"]) + f"\n\nDIFF (excerpt):\n```\n{diff}\n```\n")
    md += [f"{letters[t]}. {t}" for t in texts]
    md.append("")
open(os.path.join(HERE, "blind.md"), "w", encoding="utf-8").write("\n".join(md))
json.dump(key, open(os.path.join(HERE, "blind-key.json"), "w", encoding="utf-8"), indent=1, ensure_ascii=False)
print(len(key), "commits")
