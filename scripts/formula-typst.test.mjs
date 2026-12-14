// node --test scripts/
// The formula builder, stage 2: LaTeX → Typst (src/lib/math/typst.ts), the document's own
// commands (src/lib/math/macros.ts), editing an existing formula and Typst formulas in a document.
import { test } from "node:test";
import assert from "node:assert/strict";
import { BLOCKS } from "../src/lib/math/catalog.ts";
import { latexToTypst, typstFormulaText, fillSlots, numbersEquations, setRulePos } from "../src/lib/math/typst.ts";
import { parseMacros, katexMacros, macroBlocks } from "../src/lib/math/macros.ts";
import { padPiece, inPreamble } from "../src/lib/math/formula.ts";
import { editableInner, previewSourceMapped, splitLines, alignAtEquals, enclosingPiece, removePiece, matchHint, dropResult, insertBlock, mapFormula, previewSource } from "../src/lib/math/formula.ts";
import katex from "katex";
import { typstMathRanges } from "../src/lib/latex/mathRanges.ts";

const ty = (s) => latexToTypst(s).text;

test("typst: structures", () => {
  assert.equal(ty("\\frac{a}{b}"), "frac(a, b)");
  assert.equal(ty("\\sqrt[3]{x}"), "root(3, x)");
  assert.equal(ty("\\sqrt{x+1}"), "sqrt(x+1)");
  assert.equal(ty("x^{2}"), "x^2");
  assert.equal(ty("x^{n+1}"), "x^(n+1)");
  assert.equal(ty("a_{ij}"), "a_(i j)");
  assert.equal(ty("\\binom{n}{k}"), "binom(n, k)");
  assert.equal(ty("\\text{if } x > 0"), '"if " x > 0');
  assert.equal(ty("90^\\circ"), "90 degree");
});

test("typst: letters stay apart, numbers together", () => {
  assert.equal(ty("abc"), "a b c");
  assert.equal(ty("2\\pi r"), "2 pi r");
  assert.equal(ty("123x"), "123 x");
  assert.equal(ty("\\partial x"), "partial x");
});

test("typst: commas inside a function's arguments are escaped", () => {
  assert.equal(ty("\\frac{x_{1,2}}{2}"), "frac(x_(1\\,2), 2)");
  assert.equal(ty("x_{1,2} = 0"), "x_(1,2) = 0");
});

test("typst: fonts, accents, operators", () => {
  assert.equal(ty("\\mathbb{R}^n"), "RR^n");
  assert.equal(ty("\\mathbb{K}"), "bb(K)");
  assert.equal(ty("\\mathrm{d}x"), "upright(d)x");
  assert.equal(ty("\\mathrm{const}"), 'upright("const")');
  assert.equal(ty("\\vec{v} \\cdot \\hat{n}"), "arrow(v) dot.op hat(n)");
  assert.equal(ty("\\operatorname{Tr}(A)"), 'op("Tr")(A)');
  assert.equal(ty("\\sum_{i=1}^{n} i"), "sum_(i=1)^n i");
  assert.equal(ty("\\lim_{x \\to 0}"), "lim_(x -> 0)");
  assert.equal(ty("a \\leq b \\neq c \\Rightarrow d"), "a <= b != c => d");
  assert.equal(ty("\\left( \\frac{a}{b} \\right)"), "( frac(a, b) )");
  assert.equal(ty("a / b"), "a \\/ b");
});

test("typst: environments", () => {
  assert.equal(ty("\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}"), "mat(a, b; c, d)");
  assert.equal(ty("\\begin{bmatrix} 1 & 0 \\end{bmatrix}"), 'mat(delim: "[", 1, 0)');
  assert.equal(ty("\\begin{cases} x & \\text{if } x \\geq 0 \\\\ -x & \\text{otherwise} \\end{cases}"), 'cases(x & "if " x >= 0, -x & "otherwise")');
});

test("typst: unknown commands are named and reported", () => {
  const r = latexToTypst("\\foo{x} + \\alpha");
  assert.deepEqual(r.unknown, ["\\foo"]);
  assert.equal(r.text, "foo x + alpha");
});

test("typst: every block translates without unknown commands", () => {
  for (const b of BLOCKS) assert.deepEqual(latexToTypst(b.latex).unknown, [], b.id);
});

test("typst: an empty place filled later doesn't merge with a name", () => {
  assert.equal(ty("\\partial □"), "partial □");
  assert.equal(ty("\\int □ \\,\\mathrm{d}□"), "integral □ thin upright(d)□");
});

test("typst: insert text, empty places and the selection", () => {
  assert.deepEqual(typstFormulaText(["x^2"], "inline"), { text: "$x^2$", from: 5, to: 5 });
  assert.equal(typstFormulaText(["x^2"], "display").text, "$ x^2 $");
  assert.equal(typstFormulaText(["E = m c^2"], "numbered", { label: "eq:energy" }).text, "$ E = m c^2 $ <eq:energy>");
  assert.equal(typstFormulaText(["a &= b", "&= c"], "lines").text, "$\n  a &= b \\\n  &= c\n$");
  assert.equal(typstFormulaText(["x"], "display", { before: "Text", after: "more" }).text, "\n$ x $\n");
  const f = typstFormulaText(["frac(□, 2)"], "inline");
  assert.equal(f.text, '$frac("", 2)$');
  assert.deepEqual([f.from, f.to], [6, 8]);
  assert.equal(fillSlots('"□" + □').text, '"" + ""');
});

test("typst: equation numbering and where a #set rule goes", () => {
  assert.equal(numbersEquations('#set math.equation(numbering: "(1)")'), true);
  assert.equal(numbersEquations("#set page(numbering: \"1\")"), false);
  const doc = '#import "x.typ": *\n#set page(paper: "a4")\n\n= Intro\nText';
  assert.equal(setRulePos(doc), doc.indexOf("\n\n") + 1);
  assert.equal(setRulePos("= Intro\n#set text(lang: \"de\")"), 0);
});

test("typst: formulas in a document", () => {
  const doc = 'Cost \\$5, $x^2$ and\n$ a + b $ // $no$\n`$raw$` and $"$" + 1$';
  const r = typstMathRanges(doc).map((m) => [doc.slice(m.innerFrom, m.innerTo), m.display]);
  assert.deepEqual(r, [["x^2", false], [" a + b ", true], ['"$" + 1', false]]);
});

test("macros: newcommand, arguments, defaults, operators, def", () => {
  const pre = [
    "\\newcommand{\\R}{\\mathbb{R}}",
    "\\newcommand\\abs[1]{\\left|#1\\right|} % comment {",
    "\\renewcommand*{\\vec}[1]{\\mathbf{#1}}",
    "\\newcommand{\\pd}[2][]{\\frac{\\partial^{#1} #2}{\\partial x}}",
    "\\DeclareMathOperator{\\Tr}{Tr}",
    "\\DeclareMathOperator*{\\argmin}{arg\\,min}",
    "\\def\\half#1{\\frac{#1}{2}}",
    "\\providecommand{\\R}{\\mathbb{X}}",
  ].join("\n");
  const m = parseMacros(pre);
  assert.deepEqual(m.map((x) => [x.name, x.args, x.optional]), [
    ["\\R", 0, null], ["\\abs", 1, null], ["\\vec", 1, null], ["\\pd", 2, ""], ["\\Tr", 0, null], ["\\argmin", 0, null], ["\\half", 1, null],
  ]);
  const k = katexMacros(m);
  assert.equal(k["\\R"], "\\mathbb{R}");
  assert.equal(k["\\pd"], "\\frac{\\partial^{} #1}{\\partial x}");
  assert.equal(k["\\Tr"], "\\operatorname{Tr}");
  assert.equal(k["\\argmin"], "\\operatorname*{arg\\,min}");
  const blocks = macroBlocks(m);
  assert.equal(blocks.find((b) => b.id === "m:\\abs").latex, "\\abs{□}");
  assert.equal(blocks.find((b) => b.id === "m:\\pd").latex, "\\pd{□}");
  assert.equal(blocks.find((b) => b.id === "m:\\R").category, "Your commands");
});

test("macros render in KaTeX", async () => {
  const katex = (await import("katex")).default;
  const macros = katexMacros(parseMacros("\\newcommand{\\abs}[1]{\\left|#1\\right|}\\newcommand{\\pd}[2][]{\\frac{\\partial^{#1} #2}{\\partial x}}"));
  for (const src of ["\\abs{x}", "\\pd{f}"]) assert.doesNotThrow(() => katex.renderToString(src, { throwOnError: true, macros: { ...macros } }), src);
});

test("editing: the inside of a formula without its indentation, and back", () => {
  const inner = "\n  \\int_0^1 f\n    + g\n  \\label{eq:a}\n";
  const e = editableInner(inner);
  assert.equal(e.code, "\\int_0^1 f\n  + g\n\\label{eq:a}");
  assert.equal(e.restore(e.code), inner);
  assert.equal(e.restore("x"), "\n  x\n");
  const inline = editableInner("a+b");
  assert.equal(inline.code, "a+b");
  assert.equal(inline.restore("c"), "c");
});

test("editing: labels don't reach the preview, aligned lines do", () => {
  assert.equal(previewSourceMapped("E = mc^2 \\label{eq:e} \\nonumber"), "E = mc^{\\htmlData{kxf=7, kxt=8}{2}}  ");
  assert.equal(previewSourceMapped("a &= b \\\\ &= c \\label{x}"), "\\begin{aligned}a &= b \\\\ &= c \\end{aligned}");
  assert.deepEqual(splitLines("a = b \\\\ \\begin{pmatrix} 1 \\\\ 2 \\end{pmatrix} = c"), ["a = b", "\\begin{pmatrix} 1 \\\\ 2 \\end{pmatrix} = c"]);
  assert.equal(alignAtEquals("a = b"), "a &= b");
  assert.equal(alignAtEquals("a \\leq b = c"), "a \\leq b &= c");
});

test("preview: a click on a piece finds its text in the code", () => {
  const code = "\\frac{a+b}{□} = x^2_{i} \\sqrt[3]{y}";
  const src = previewSourceMapped(code, 0, { from: 6, to: 9 });
  const pieces = [...src.matchAll(/kxf=(\d+), kxt=(\d+)/g)].map((m) => code.slice(+m[1], +m[2]));
  assert.deepEqual(pieces, ["\\frac{a+b}{□}", "a+b", "2", "i", "\\sqrt[3]{y}", "3", "y"]);
  assert.match(src, /\\htmlClass\{kx-picked\}\{\\htmlData\{kxf=6, kxt=9\}/);
  assert.match(src, /\\htmlClass\{kx-slot kx-slot-active\}/);
  // An environment is one piece; text keeps its braces as they are.
  assert.equal(previewSourceMapped("\\begin{pmatrix} a \\end{pmatrix} \\text{if }"), "\\htmlData{kxf=0, kxt=31}{\\begin{pmatrix} a \\end{pmatrix}} \\text{if }");
});

test("preview: every block renders with its pieces marked", async () => {
  const katex = (await import("katex")).default;
  const trust = (c) => c.command === "\\htmlClass" || c.command === "\\htmlData";
  for (const b of BLOCKS) {
    const filled = b.latex.replaceAll("□", "x");
    for (const c of [b.latex, filled]) assert.doesNotThrow(() => katex.renderToString(previewSourceMapped(c, 0), { throwOnError: true, strict: "ignore", trust }), `${b.id}: ${c}`);
  }
});

test("pieces: a larger part, step by step", () => {
  const code = "a = \\frac{x^{2}}{2} + b";
  const steps = [];
  let r = { from: code.indexOf("2}"), to: code.indexOf("2}") + 1 };
  for (let p; (p = enclosingPiece(code, r.from, r.to)); r = p) steps.push(code.slice(p.from, p.to));
  assert.deepEqual(steps, ["^{2}", "x^{2}", "\\frac{x^{2}}{2}"]);
});

test("pieces: removing an argument leaves a box, a block goes", () => {
  const code = "a = \\frac{1}{2} + b";
  const num = code.indexOf("1");
  assert.deepEqual(removePiece(code, num, num + 1), { code: "a = \\frac{□}{2} + b", from: num, to: num + 1 });
  const f = code.indexOf("\\frac");
  assert.equal(removePiece(code, f, f + "\\frac{1}{2}".length).code, "a = + b");
  // An exponent with its ^.
  const x = "x^{2} + 1";
  assert.equal(removePiece(x, 1, 5).code, "x + 1");
  // An empty box: its block goes when all of its boxes are empty …
  assert.equal(removePiece("x + \\frac{□}{□}", 10, 11).code, "x +");
  // … otherwise the block is selected first, and nothing is lost.
  assert.deepEqual(removePiece("\\frac{□}{2}", 6, 7), { code: "\\frac{□}{2}", from: 0, to: 11 });
  // A matrix as a whole.
  const m = "A = \\begin{pmatrix} 1 \\end{pmatrix}";
  assert.equal(removePiece(m, 4, m.length).code, "A =");
});

test("search hints: the searched word marked in the name, nothing from the keywords", () => {
  const frac = BLOCKS.find((b) => b.id === "frac");
  assert.deepEqual(matchHint("frac", frac), [{ text: "Frac", hit: true }, { text: "tion", hit: false }]);
  assert.deepEqual(matchHint("Bruch", frac), [{ text: "Fraction", hit: false }]);
  assert.deepEqual(matchHint("", frac), [{ text: "Fraction", hit: false }]);
});

test("dropping a block: fill, wrap, before and after, with the new block marked", () => {
  const code = "x = \\frac{a}{□}";
  const box = code.indexOf("□");
  const fill = dropResult(code, box, box + 1, "\\sqrt{□}");
  assert.equal(fill.edit.code, "x = \\frac{a}{\\sqrt{□}}");
  assert.equal(fill.marked, "x = \\frac{a}{\\htmlClass{kx-new}{\\sqrt{□}}}");
  const a = code.indexOf("{a}") + 1;
  assert.equal(dropResult(code, a, a + 1, "\\sqrt{□}").edit.code, "x = \\frac{\\sqrt{a}}{□}");
  assert.equal(dropResult(code, a, a, "\\sqrt{□}").edit.code, "x = \\frac{\\sqrt{□}a}{□}");
  assert.equal(dropResult(code, a + 1, a + 1, "+").edit.code, "x = \\frac{a+}{□}");
  // A block with several lines goes in unmarked.
  const lines = dropResult("", 0, 0, "□ \\\\ □");
  assert.equal(lines.marked, lines.edit.code);
});

test("a block put in place of a braceless exponent or index gets braces", () => {
  const code = "b^2 - x_i";
  const two = code.indexOf("2");
  assert.equal(dropResult(code, two, two + 1, "\\sqrt{□}").edit.code, "b^{\\sqrt{2}} - x_i");
  const i = code.indexOf("i");
  assert.equal(insertBlock(code, i, i + 1, "\\alpha").code, "b^2 - x_\\alpha");
  assert.equal(insertBlock(code, i, i + 1, "□+1").code, "b^2 - x_{i+1}");
  // With braces already there nothing changes.
  assert.equal(insertBlock("b^{2}", 3, 4, "\\sqrt{□}").code, "b^{\\sqrt{2}}");
});

test("the result shown while dragging renders wherever the block is dropped", () => {
  const formulas = ["x_{1,2} = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}", "e^{i\\pi} + 1 = 0", "\\sum_{k=1}^n k^2", "x_i^2 + \\hat{y}_j"];
  for (const code of formulas) {
    for (const p of mapFormula(code).pieces) {
      for (const [from, to] of [[p.from, p.from], [p.to, p.to], [p.from, p.to]]) {
        for (const tpl of ["\\sqrt{□}", "\\alpha", "\\frac{□}{□}"]) {
          const script = /[\^_]\s*$/.test(code.slice(0, p.from)) && code[p.from] !== "{" ? [p.from, p.to] : undefined;
          const { marked } = dropResult(code, from, to, tpl, script);
          assert.doesNotThrow(() => katex.renderToString(previewSource(marked), { trust: true, strict: false }), `${code} [${from},${to}] ${tpl}: ${marked}`);
        }
      }
    }
  }
});

test("a block dropped before, after or on the 2 of b^2 stays in the exponent", () => {
  const code = "b^2 - 4ac";
  const t = "\\sqrt{□}";
  assert.equal(dropResult(code, 2, 2, t, [2, 3]).edit.code, "b^{\\sqrt{□}2} - 4ac");
  assert.equal(dropResult(code, 3, 3, t, [2, 3]).edit.code, "b^{2\\sqrt{□}} - 4ac");
  assert.equal(dropResult(code, 2, 3, t, [2, 3]).edit.code, "b^{\\sqrt{2}} - 4ac");
  // Without `script` (after the whole b^2, beside it) it goes outside.
  assert.equal(dropResult(code, 3, 3, "+", undefined).edit.code, "b^2+ - 4ac");
});

test("several lines: the & goes to an = of the line itself", () => {
  assert.equal(alignAtEquals("\\sum_{i=1}^{n} q^i = \\frac{1-q^{n+1}}{1-q}"), "\\sum_{i=1}^{n} q^i &= \\frac{1-q^{n+1}}{1-q}");
  assert.equal(alignAtEquals("\\sum_{i=1}^{n} i"), "\\sum_{i=1}^{n} i");
  assert.equal(alignAtEquals("f(x=1) = 2"), "f(x=1) &= 2");
  assert.equal(alignAtEquals("\\begin{cases} a = 1 \\end{cases} = b"), "\\begin{cases} a = 1 \\end{cases} &= b");
  assert.equal(alignAtEquals("a \\{ = b"), "a \\{ &= b");
  assert.equal(alignAtEquals("a := b"), "a := b");
});

test("a piece put into a formula doesn't grow together with its neighbours", () => {
  assert.deepEqual(padPiece("x", "\\alpha + \\beta", "", false), { text: " x", shift: 1 });
  assert.deepEqual(padPiece("\\alpha", "2", "x", false), { text: "\\alpha ", shift: 0 });
  assert.deepEqual(padPiece("x", "a + ", " + b", false), { text: "x", shift: 0 });
  assert.deepEqual(padPiece("x", "a", "b", false), { text: "x", shift: 0 });
  assert.deepEqual(padPiece("\\alpha", "", "^2", false), { text: "\\alpha", shift: 0 });
  // Typst: letters side by side are one name.
  assert.deepEqual(padPiece("frac(1, 2)", "x", "", true), { text: " frac(1, 2)", shift: 1 });
  assert.deepEqual(padPiece("alpha", "2 ", "x", true), { text: "alpha ", shift: 0 });
  assert.deepEqual(padPiece("(a)", "x", "y", true), { text: "(a)", shift: 0 });
});

test("before \\begin{document} is not a place for a formula", () => {
  const doc = "\\documentclass{article}\n% \\begin{document}\n\\usepackage{amsmath}\n\\begin{document}\nText\n";
  assert.equal(inPreamble(doc, 0), true);
  assert.equal(inPreamble(doc, doc.indexOf("\\usepackage")), true);
  assert.equal(inPreamble(doc, doc.indexOf("Text")), false);
  // A chapter file has no preamble.
  assert.equal(inPreamble("\\section{A}\nText", 0), false);
});

test("Typst: # and $ keep their backslash", () => {
  assert.equal(ty("\\# + \\$"), "\\# + \\$");
});
