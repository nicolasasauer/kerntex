// node --test scripts/
// The formula builder (src/lib/math/) and finding formulas in a document (src/lib/latex/mathRanges.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { BLOCKS, CATEGORIES, SLOT } from "../src/lib/math/catalog.ts";
import { searchBlocks, insertBlock, nextSlot, slots, previewSource, activeSlot, formulaText, suggestLabel, fold, SLOT as SLOT2 } from "../src/lib/math/formula.ts";
import { mathRanges, mathAt, katexSource } from "../src/lib/latex/mathRanges.ts";

const names = (q) => searchBlocks(q, BLOCKS).slice(0, 3).map((b) => b.name);

test("catalogue: unique ids, every category used, one slot character", () => {
  const ids = BLOCKS.map((b) => b.id);
  assert.equal(new Set(ids).size, ids.length);
  for (const c of CATEGORIES) assert.ok(BLOCKS.some((b) => b.category === c), c);
  assert.equal(SLOT, SLOT2);
  assert.ok(BLOCKS.length >= 180, `${BLOCKS.length} blocks`);
});

test("catalogue: braces balance in every block", () => {
  for (const b of BLOCKS) {
    let depth = 0;
    const src = b.latex.replace(/\\[{}]/g, "");
    for (const ch of src) {
      if (ch === "{") depth++;
      if (ch === "}") depth--;
      assert.ok(depth >= 0, b.id);
    }
    assert.equal(depth, 0, b.id);
    const begins = (b.latex.match(/\\begin\{/g) ?? []).length;
    assert.equal(begins, (b.latex.match(/\\end\{/g) ?? []).length, b.id);
  }
});

test("search: everyday words in English and German", () => {
  assert.equal(names("fraction")[0], "Fraction");
  assert.equal(names("Bruch")[0], "Fraction");
  assert.equal(names("geteilt durch")[0], "Fraction");
  assert.equal(names("wurzel")[0], "Square root");
  assert.equal(names("ungefähr")[0], "Approximately (≈)");
  assert.equal(names("ungefaehr")[0], "Approximately (≈)");
  assert.equal(names("daraus folgt")[0], "Implies (⇒)");
  assert.equal(names("mitternachtsformel")[0], "Quadratic formula");
  assert.equal(names("reelle zahlen")[0], "Real numbers ℝ");
});

test("search: by command, with or without backslash", () => {
  assert.equal(names("\\frac")[0], "Fraction");
  assert.equal(names("sqrt")[0], "Square root");
  assert.equal(names("\\leq")[0], "Less or equal (≤)");
});

test("search: empty query lists everything, nonsense nothing", () => {
  assert.equal(searchBlocks("  ", BLOCKS).length, BLOCKS.length);
  assert.deepEqual(searchBlocks("qwxyzzy", BLOCKS), []);
});

test("fold: case and accents", () => {
  assert.equal(fold("Größer"), fold("groesser"));
  assert.equal(fold("Ähnlich"), "ahnlich");
});

test("insertBlock: fills the selected slot and selects the block's first slot", () => {
  let e = insertBlock("", 0, 0, `\\frac{${SLOT}}{${SLOT}}`);
  assert.equal(e.code, "\\frac{□}{□}");
  assert.deepEqual([e.from, e.to], [6, 7]);
  e = insertBlock(e.code, e.from, e.to, "\\pi");
  assert.equal(e.code, "\\frac{\\pi}{□}");
  assert.deepEqual([e.from, e.to], [9, 9]);
  const n = nextSlot(e.code, e.to);
  assert.equal(n, 11);
  e = insertBlock(e.code, n, n + 1, `\\sqrt{${SLOT}}`);
  assert.equal(e.code, "\\frac{\\pi}{\\sqrt{□}}");
});

test("insertBlock: a selection goes into the first slot", () => {
  const e = insertBlock("a + x", 4, 5, `\\sqrt{${SLOT}}`);
  assert.equal(e.code, "a + \\sqrt{x}");
  assert.deepEqual([e.from, e.to], [12, 12]);
  const p = insertBlock("ab", 0, 2, `${SLOT}^{${SLOT}}`);
  assert.equal(p.code, "ab^{□}");
  assert.deepEqual([p.from, p.to], [4, 5]);
});

test("insertBlock: commands are kept apart from letters", () => {
  assert.equal(insertBlock("\\pi", 3, 3, "x").code, "\\pi x");
  assert.equal(insertBlock("x", 0, 0, "\\alpha").code, "\\alpha x");
  assert.equal(insertBlock("2", 1, 1, "\\pi").code, "2\\pi");
});

test("slots, nextSlot backwards, activeSlot and the preview source", () => {
  const code = "\\frac{□}{□}";
  assert.deepEqual(slots(code), [6, 9]);
  assert.equal(nextSlot(code, 9, true), 6);
  assert.equal(nextSlot(code, 10), null);
  assert.equal(activeSlot(code, 9, 10), 1);
  assert.equal(activeSlot(code, 3, 3), null);
  assert.equal(previewSource(code, 1), "\\frac{\\htmlClass{kx-slot}{\\phantom{X}}}{\\htmlClass{kx-slot kx-slot-active}{\\phantom{X}}}");
  assert.equal(previewSource("a &= b \\\\ &= c"), "\\begin{aligned}a &= b \\\\ &= c\\end{aligned}");
  assert.equal(previewSource("\\begin{pmatrix} a & b \\end{pmatrix}"), "\\begin{pmatrix} a & b \\end{pmatrix}");
});

test("formulaText: the four forms, slots left empty with the cursor on the first", () => {
  assert.deepEqual(formulaText("x^2", "inline"), { text: "$x^2$", cursor: 5 });
  assert.equal(formulaText("x^2", "display").text, "\\[\n  x^2\n\\]");
  assert.equal(formulaText("E = mc^2", "numbered", { label: "eq:energy" }).text, "\\begin{equation}\n  E = mc^2\n  \\label{eq:energy}\n\\end{equation}");
  assert.equal(formulaText("a = b \\\\ = c", "lines").text, "\\begin{align}\n  a &= b \\\\\n  &= c\n\\end{align}");
  assert.equal(formulaText("a &\\leq b", "lines").text, "\\begin{align}\n  a &\\leq b\n\\end{align}");
  const f = formulaText("\\frac{□}{2}", "inline");
  assert.deepEqual(f, { text: "$\\frac{}{2}$", cursor: 7 });
  assert.equal(formulaText("x", "raw").text, "x");
});

test("formulaText: display formulas get lines of their own inside a paragraph", () => {
  assert.equal(formulaText("x", "display", { before: "Text", after: "more" }).text, "\n\\[\n  x\n\\]\n");
  assert.equal(formulaText("x", "display", { before: "  ", after: "" }).text, "\\[\n  x\n\\]");
  assert.equal(formulaText("x", "inline", { before: "Text", after: "more" }).text, "$x$");
});

test("suggestLabel: from the block's name, unique in the project", () => {
  assert.equal(suggestLabel("Quadratic formula", []), "eq:quadratic-formula");
  assert.equal(suggestLabel("Quadratic formula", ["eq:quadratic-formula"]), "eq:quadratic-formula-2");
  assert.equal(suggestLabel(null, []), "eq:formula");
  assert.equal(suggestLabel("Satz des Pythagoras über Dreiecke", []), "eq:satz-des-pythagoras");
});

test("mathRanges: delimiters, environments, escapes, comments and verbatim", () => {
  const doc = [
    "Cost \\$5 and $a+b$ % $not math$",
    "\\[ x \\] and \\( y \\) and $$z$$",
    "\\begin{align*} a &= b \\end{align*}",
    "\\begin{verbatim} $no$ \\end{verbatim}",
    "\\verb|$no$| done",
  ].join("\n");
  const found = mathRanges(doc).map((r) => [doc.slice(r.innerFrom, r.innerTo).trim(), r.display, r.env]);
  assert.deepEqual(found, [
    ["a+b", false, null],
    ["x", true, null],
    ["y", false, null],
    ["z", true, null],
    ["a &= b", true, "align*"],
  ]);
});

test("mathRanges: an inline formula never runs over a blank line, unclosed ones are dropped", () => {
  assert.deepEqual(mathRanges("a $b\n\nc$ d"), []);
  assert.deepEqual(mathRanges("\\[ x"), []);
});

test("mathAt and katexSource", () => {
  const doc = "See \\begin{equation}\n  E = mc^2 \\label{eq:e} % energy\n\\end{equation} and $x$.";
  const r = mathAt(doc, doc.indexOf("mc"));
  assert.equal(r?.env, "equation");
  assert.equal(katexSource(doc, r), "E = mc^2");
  assert.equal(mathAt(doc, 1), null);
  assert.equal(mathAt(doc, doc.indexOf("$x$"))?.display, false);
  const al = "\\begin{align} a &= b \\nonumber \\\\ c &= d \\end{align}";
  assert.equal(katexSource(al, mathAt(al, 16)), "\\begin{aligned} a &= b  \\\\ c &= d \\end{aligned}");
});

test("every block renders in KaTeX, empty places included", async () => {
  const katex = (await import("katex")).default;
  const trust = (ctx) => ctx.command === "\\htmlClass";
  for (const b of BLOCKS) {
    assert.doesNotThrow(() => katex.renderToString(previewSource(b.latex), { throwOnError: true, displayMode: true, trust, strict: "ignore" }), b.id);
  }
});

test("formulaText: several lines in one formula become an aligned block", () => {
  assert.equal(formulaText("a &= b \\\\ &= c", "display").text, "\\[\n  \\begin{aligned}\n    a &= b \\\\\n    &= c\n  \\end{aligned}\n\\]");
  assert.equal(formulaText("a &= b \\\\ &= c", "inline").text, "$\\begin{aligned} a &= b \\\\ &= c \\end{aligned}$");
  // A matrix's own rows don't count.
  assert.equal(formulaText("\\begin{pmatrix} a \\\\ b \\end{pmatrix}", "display").text, "\\[\n  \\begin{pmatrix} a \\\\ b \\end{pmatrix}\n\\]");
});
