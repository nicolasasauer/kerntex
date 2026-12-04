# Commit message suggestions: evaluation

Results of the tests for issue #26 (commit messages from small local models), run in December 2026.
Milestone M1 is built: the rule-based suggestion now starts from **change facts** (`src-tauri/src/core/changes.rs`).
This document asks two questions:

1. How good are the rule-based messages on real commits?
2. How much do small local models (CPU only) add on top of them, and in which setup?

## Short answer

- **Facts plus the rule-based draft is the only model setup that beat the rules**, and only by a small margin:
  - Qwen3.5-2B: 52 points, Qwen3.5-0.8B: 50, rules: 49, out of 80.
  - Each of these produced 1 wrong message in 40.
- **Giving the model the raw diff is unsafe.**
  - It finds the most specific wording (2B: 16 of 40 rated "good").
  - It is also often wrong: 7 of 40 for 2B, 16 of 40 for 0.8B.
  - Never send the bare diff to a small model.
- **Better facts helped more than any model.** Fixing ten rule weaknesses found while reading the outputs gave this result on held-out commits:
  - new rules better in 15 of 24 commits whose message changed;
  - equal in 9;
  - worse in none.
- **Speed is fine on CPU.** About 2.3–2.6 s per message (p50) for both models, under 3 s at p95 with facts.
  - 2B with the raw diff: p95 3.8 s.
  - Prompts are about 450–600 tokens; the longest was 3,400 with the diff.
- **0.8B vs 2B.**
  - 2B is a bit better and slightly more reliable.
  - The download is 1.94 GB, not the ~1.3 GB we estimated.
  - 0.8B (735 MB) is almost as good in draft mode.

## Method

### Corpus

Commits were replayed from five public LaTeX/Typst repositories. Each commit was a non-merge commit that touched `*.tex`, `*.typ` or `*.bib`, with at most 40 files. Repositories:

| Repository | Kind | Used for |
|---|---|---|
| Gekkio/gb-ctr | Typst technical reference | facts, models, held-out |
| hmemcpy/milewski-ctfp-pdf | LaTeX book | facts, models, held-out |
| sefakilic/thesis | LaTeX thesis | facts, models, held-out |
| xu-cheng/thesis | LaTeX thesis (preamble-heavy) | facts, models, held-out |
| zachd/masters-thesis | LaTeX thesis | facts only (cloned for coverage) |

The replay tool is `src-tauri/examples/msg_eval.rs`:

```
cargo run --example msg_eval -- <repo> [max]
```

For each commit it prints one JSON line with:
- the real subject,
- the changed files,
- the facts,
- the rule-based message,
- up to 8 KB of diff.

40 commits per repository (160 in total) were replayed. **Ten per repository (40) were sampled for the model comparison.**

### Models and runtime

- Models: Qwen3.5-0.8B and Qwen3.5-2B, GGUF builds from the LM Studio catalog.
- Settings: CPU only (`--gpu off`), context 6,144, temperature 0, one line, `max_tokens` 60.
- LFM2.5-1.2B was planned but skipped. The catalog entry offered no GGUF build, and Hugging Face rate-limited the downloads. Its licence (LFM Open License) would need a separate review before shipping anyway.

### Modes

| Mode | The model gets |
|---|---|
| `facts` | the change facts, plus five made-up examples in the same format |
| `draft` | the facts plus the rule-based message as a draft to improve |
| `diff` | the raw diff only (the naive baseline) |

### Validator

The validator runs on every answer, as the shipped harness would. An answer is rejected if:
- it is empty or longer than 72 characters;
- it contains LaTeX/Typst markup or "diff";
- it contains quoted names or identifiers (digits, `_`, `:`, camelCase, file names) that are not in the input;
- it contains names copied from the few-shot examples;
- it says nothing ("Update files").

A rejected answer falls back to the rule-based message. Most rejections were "too long" (11), "markup" (3) and invented names (2).

### Blind rating

- Each sampled commit was listed with its real subject, its facts and a diff excerpt.
- All candidate messages were shuffled under letters. The key was kept in a separate file, and identical texts got one letter.
- I (Claude) rated every candidate:
  - **2** = correct and specific
  - **1** = correct but vague
  - **0** = wrong or misleading
- Caveat: the rater also wrote the rules, so it may recognise their style despite the shuffling. The rubric is one rater's judgement, not a user study.

## Results

### Speed and validity (40 commits, CPU)

| Model | Mode | p50 | p95 | Valid | Prompt tokens (p50) |
|---|---|---|---|---|---|
| Qwen3.5-0.8B | facts | 2.3 s | 2.6 s | 92 % | 542 |
| Qwen3.5-0.8B | draft | 2.3 s | 2.6 s | 95 % | 592 |
| Qwen3.5-0.8B | diff | 2.4 s | 3.2 s | 75 % | 466 |
| Qwen3.5-2B | facts | 2.4 s | 2.8 s | 92 % | 542 |
| Qwen3.5-2B | draft | 2.4 s | 2.7 s | 98 % | 592 |
| Qwen3.5-2B | diff | 2.6 s | 3.8 s | 80 % | 466 |

Throughput: about 73 tokens/s for 0.8B and 37 tokens/s for 2B. The time is mostly prompt processing.

### Blind scores (40 commits, max 80)

| Source | Score | Avg | 2 = good | 1 = vague | 0 = wrong |
|---|---|---|---|---|---|
| Qwen3.5-2B, draft | 52 | 1.30 | 13 | 26 | 1 |
| Qwen3.5-0.8B, draft | 50 | 1.25 | 11 | 28 | 1 |
| Rules (before the fixes below) | 49 | 1.23 | 10 | 29 | 1 |
| Qwen3.5-2B, diff | 49 | 1.23 | 16 | 17 | 7 |
| Qwen3.5-2B, facts | 46 | 1.15 | 11 | 24 | 5 |
| Qwen3.5-0.8B, facts | 42 | 1.05 | 10 | 22 | 8 |
| Qwen3.5-0.8B, diff | 38 | 0.95 | 14 | 10 | 16 |

Examples:

| Real subject | Rules | Model |
|---|---|---|
| fix warning, set \pgfplotsset{compat=1.16} | Update preamble (pgfplotsset) | 2B draft: *Update pgfplots compatibility to 1.16* |
| generate pdf/a 2-b file | Update preamble (pdfx options and declaretheorem) | 2B draft: *Update pdfx options to a-2b* |
| Remove personal info from cv | Edit curriculumvitae.tex | 2B diff: *Remove old address from curriculumvitae.tex* |
| typo | Change “five” to “four” in “Acknowledgements” | 2B diff: *Remove redundant mention of Dr. LI Yafei in acknowledgements* (wrong) |
| fix typo | Fix typo “After” → “after” in “A tandem model…” | 2B diff: *Fix typo: remove "already" from sentence* (wrong) |
| Update clocks.typ | Remove “use” from “System clock” | 2B diff: *Revise clocks.typ to remove redundant RTC description* (wrong) |

The diff mode fails in a typical way. It writes a plausible message about something the diff does not show, or it says more than the change does. The validator cannot catch this, because the words are in the diff.

The facts mode without a draft did worse than the rules. The models dropped details that the rules keep (names, versions, typo pairs).

### Rule fixes found by reading the outputs

Reading every rated message showed ten weaknesses in the rules. All ten are fixed in this change, each with a unit test (`findings_from_real_commits`):

1. Words moved into math or markup (`\code{T}` → `$T$`) were counted as removed text. They are now "update formatting in X".
2. A `\usepackage` line inherited the name of the multi-line command above it ("update preamble (makeatother)" after adding a package).
3. The same replacement in several places is now one part: *Change “statement” to “clause” in 3 sections*.
4. New chapter files and package changes come earlier in the message.
5. Equations in a section the message already names are no longer named twice: *…, add 1 equation*.
6. A citation dropped in one section and added in another is "move citation of k".
7. A single short preamble change says itself, for example:
   - *Add “includefoot” to geometry*
   - *Change “November 2018” to “February 2019” in date*
   - *Add “\def\par{}” to preamble*
8. Spaces inside option lists (`[12pt, draft]` vs `[12pt,draft]`) are no change.
9. A heading whose markup changed but whose title did not is "update heading “X”". This was the hyperref `\texorpdfstring` fixes.
10. Comment-only changes in a settings file are "update comments in X", not "update preamble.tex".

Clippy also caught a bug introduced earlier on this branch: the CRLF → LF normalisation of file text had become a no-op. It is fixed.

### Held-out check of the fixes

The fixes were tuned on the 40 sampled commits, so re-rating those would flatter them. Instead, old and new rules were compared on the other 120 commits:
- **24** of them got a different message; these were rated blind (A/B shuffled).
- In total, 42 of the 160 rule messages changed (18 of them among the 40 sampled).

| | Score (max 48) | 2 = good | 1 = vague | 0 = wrong |
|---|---|---|---|---|
| Old rules | 25 | 3 | 19 | 2 |
| New rules | 42 | 18 | 6 | 0 |

The new rules were better in 15 commits, equal in 9, and worse in none.

The model rows above were measured against the old rules. With the new rules as the baseline, the gap to the draft mode is probably smaller still.

## Recommendations for M2/M3

- **Ship the rules as the default.** They are instant and deterministic. They are now often specific: they name sections, typo pairs, package versions and preamble values.
- **If a model is added, use draft mode only.** That means facts plus the rule message, validator, and fallback to the rules. The model's job is to rephrase, not to discover.
- **Prefer the 0.8B model as the first step.**
  - Its draft score is within noise of 2B.
  - It is about 2.6× smaller (735 MB vs 1.94 GB).
  - It is about twice as fast per token.
  - Offer 2B only as an option.
- **Never send the raw diff.** If facts miss something, add a fact (as above) rather than more diff.
- **Keep the validator.** It also guards against copied few-shot names and markup.
- **Before shipping a model, repeat this evaluation:**
  - with the new rules as the baseline;
  - with a second rater, or the real subjects as a weak reference;
  - with the bundled runtime instead of LM Studio.
  Prompt processing dominates the time, so also measure on a low-end laptop.

## Reproducing

1. Clone the repositories above.
2. For each one, run `cargo run --example msg_eval -- <repo> 40 > eval-<name>.jsonl`.
3. The Python scripts in `scripts/commit-eval/` drive LM Studio, build the blind sheets and unblind the scores. Each script's docstring says how to run it.
They expect the `eval-*.jsonl` files next to them.
The ratings and blind keys used in this document are in the same folder:
- `scores.json` and `blind-key.json` for the model comparison;
- `heldout-*.json` for the held-out check.
