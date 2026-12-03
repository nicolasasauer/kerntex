"""Compare commit messages from small local models (via LM Studio, CPU only)
with the rule-based ones, on real commits (eval-*.jsonl from msg_eval).

MODES=facts,draft python llm_eval.py <out.jsonl> <model-key> [<model-key> ...]
"""
import json, glob, os, re, subprocess, sys, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
LMS = os.path.expanduser("~/.lmstudio/bin/lms")
API = "http://localhost:1234/api/v0/chat/completions"
PER_REPO = 10
MODES = os.environ.get("MODES", "facts,draft,diff").split(",")

SYSTEM = (
    "You write the subject line of a Git commit for a LaTeX or Typst document. "
    "You get a list of facts about what changed. Write ONE line in the imperative mood "
    "(Add, Fix, Revise, Update, Remove ...), at most 72 characters, in English. "
    "Put the most important change first. Say what changed in the content, not which commands changed. "
    "Only use names that appear in the facts. No quotes around the line, no final period, no explanation."
)
SYSTEM_DIFF = (
    "You write the subject line of a Git commit for a LaTeX or Typst document. "
    "You get the diff. Write ONE line in the imperative mood (Add, Fix, Revise, Update, Remove ...), "
    "at most 72 characters, in English. Put the most important change first. "
    "No quotes around the line, no final period, no explanation."
)
# Made-up examples in the facts format; their names must not leak into answers (LEAK).
SHOTS = [
    ("report.tex › “Methods”: figure added “Layout of the test rig”\nreport.tex › “Introduction”: citations added: miller2018\nimg/rig.png: image added",
     "Add figure of the test rig layout, cite miller2018"),
    ("paper.tex › “Discussion”: text revised (53 words added, 30 removed): “We think” → “The data suggest”; +“in dry years”\n"
     "paper.tex › “Outlook”: text extended (49 words added, 0 removed): +“A follow-up study could measure…”",
     "Revise discussion and extend outlook"),
    ("notes.tex › “Basics”: typos fixed (2): “teh” → “the”; “wich” → “which”",
     "Fix typos in basics"),
    ("setup.tex: packages added: booktabs\nsetup.tex: packages removed: colortbl\n"
     "setup.tex: preamble changed (geometry options): “\\usepackage[margin=2cm]{geometry}” → “\\usepackage[margin=3cm]{geometry}”",
     "Use booktabs instead of colortbl, widen margins to 3cm"),
    ("lit.bib: references added: park2015 “Soil Moisture Sensing”\nch2.tex › “Related work”: citations added: park2015\n"
     "ch2.tex › “Related work”: text extended (41 words added, 2 removed): +“Park et al. measured soil moisture…”",
     "Extend related work with Park 2015 on soil moisture sensing"),
]
LEAK = {"test rig", "miller2018", "booktabs", "colortbl", "park2015", "soil moisture", "3cm", "outlook", "basics"}


def facts_text(r):
    return "\n".join(r["facts"]) or "(no facts)"


def messages(mode, r):
    if mode == "diff":
        return [{"role": "system", "content": SYSTEM_DIFF}, {"role": "user", "content": r["diff"][:8000] or "(empty diff)"}]
    msgs = [{"role": "system", "content": SYSTEM}]
    for facts, out in SHOTS:
        msgs.append({"role": "user", "content": "Facts:\n" + facts + ("\nDraft: (none)" if mode == "draft" else "")})
        msgs.append({"role": "assistant", "content": out})
    user = "Facts:\n" + facts_text(r)
    if mode == "draft":
        user += "\nDraft: " + r["rules"]
    msgs.append({"role": "user", "content": user})
    return msgs


def call(model, msgs):
    body = json.dumps({"model": model, "messages": msgs, "temperature": 0, "max_tokens": 60, "stop": ["\n"], "stream": False}).encode()
    req = urllib.request.Request(API, body, {"Content-Type": "application/json"})
    t = time.time()
    with urllib.request.urlopen(req, timeout=300) as resp:
        data = json.load(resp)
    took = time.time() - t
    text = data["choices"][0]["message"]["content"] or ""
    return text, took, data.get("usage", {}), data.get("stats", {})


QUOTED = re.compile(r"\"([^\"]{3,})\"")


def validate(out, r):
    """(cleaned message or None, reason)"""
    thinking = "<think>" in out
    out = re.sub(r"<think>.*?</think>", "", out, flags=re.S).strip()
    out = out.strip().strip("`").strip()
    if out.lower().startswith(("commit message:", "subject:")):
        out = out.split(":", 1)[1].strip()
    if len(out) >= 2 and out[0] == out[-1] and out[0] in "\"'":
        out = out[1:-1]
    out = out.rstrip(".").replace("...", "…")
    if thinking and not out:
        return None, "thinking"
    if not out:
        return None, "empty"
    if len(out) > 72:
        return None, "too long"
    if re.search(r"\\[a-zA-Z]+|#(figure|set|show|import)\b|```|\bdiff\b|\bline \d+", out):
        return None, "markup"
    known = (facts_text(r) + " " + r.get("diff", "") + " " + r["rules"]).lower()
    for q in QUOTED.findall(out.replace("“", '"').replace("”", '"')):
        if q.lower().rstrip("…") not in known:
            return None, f"invented “{q}”"
    for leak in LEAK:
        if leak in out.lower() and leak not in known:
            return None, f"copied from example “{leak}”"
    # Identifiers (digits, _, :, camelCase, file names) must come from the input.
    for tok in re.findall(r"[\w.:+-]+", out):
        t = tok.strip(".:,+-").lower()
        if (re.search(r"\d|_|:|\.[a-z]{2,4}$", t) or re.search(r"[a-z][A-Z]", tok)) and t not in known:
            return None, f"invented “{tok}”"
    if out.lower() in {"update files", "update document", "minor changes", "update"}:
        return None, "says nothing"
    return out, "ok"


def sample():
    rows = []
    for f in sorted(glob.glob(os.path.join(HERE, "eval-*.jsonl"))):
        lines = [json.loads(l) for l in open(f, encoding="utf-8")]
        step = max(1, len(lines) // PER_REPO)
        rows += lines[::step][:PER_REPO]
    return rows


def main():
    out_path, models = sys.argv[1], sys.argv[2:]
    rows = sample()
    with open(out_path, "w", encoding="utf-8") as out:
        for key in models:
            ident = "kerntex-eval"
            subprocess.run([LMS, "unload", ident], capture_output=True)
            r = subprocess.run([LMS, "load", key, "--gpu", "off", "-c", "6144", "--identifier", ident, "-y"], capture_output=True, text=True)
            if r.returncode != 0:
                print("load failed", key, r.stdout[-500:], r.stderr[-500:], flush=True)
                continue
            call(ident, [{"role": "user", "content": "Hi"}])  # warm-up
            for mode in MODES:
                for row in rows:
                    try:
                        raw, took, usage, stats = call(ident, messages(mode, row))
                    except Exception as e:  # noqa: BLE001
                        raw, took, usage, stats = f"<error {e}>", 0, {}, {}
                    msg, why = validate(raw, row)
                    rec = {"model": key, "mode": mode, "repo": row["repo"], "commit": row["commit"], "real": row["real"],
                           "rules": row["rules"], "facts": row["facts"], "raw": raw, "final": msg or row["rules"], "valid": msg is not None,
                           "why": why, "seconds": round(took, 2), "prompt_tokens": usage.get("prompt_tokens"), "tps": stats.get("tokens_per_second")}
                    out.write(json.dumps(rec, ensure_ascii=False) + "\n")
                    out.flush()
                    print(f"{key[:18]:18} {mode:5} {took:5.1f}s {why[:14]:14} | {(msg or raw)[:70]}", flush=True)
            subprocess.run([LMS, "unload", ident], capture_output=True)


if __name__ == "__main__":
    main()
