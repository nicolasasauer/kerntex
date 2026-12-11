// node --test scripts/
// Document outline (src/lib/latex/outline.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  parseLatex, parseTypst, buildOutline, nestOutline, currentIndex, cleanLatexTitle, blankLatexComments, joinRel, FLOAT_LEVEL,
} from "../src/lib/latex/outline.ts";

const titles = (entries) => entries.map((e) => `${e.kind}${e.starred ? "*" : ""}:${e.title}@${e.line}`);

test("LaTeX: all sectioning levels, in order, with lines", () => {
  const tex = [
    "\\part{One}",
    "\\chapter{Intro}",
    "\\section{Motivation}",
    "\\subsection{Why}",
    "\\subsubsection{Really}",
    "\\paragraph{Note}",
    "\\subparagraph{Tiny}",
  ].join("\n");
  const { entries } = parseLatex(tex, "main.tex");
  assert.deepEqual(titles(entries), [
    "part:One@1", "chapter:Intro@2", "section:Motivation@3", "subsection:Why@4", "subsubsection:Really@5", "paragraph:Note@6", "subparagraph:Tiny@7",
  ]);
  assert.deepEqual(entries.map((e) => e.level), [0, 1, 2, 3, 4, 5, 6]);
});

test("LaTeX: starred headings, optional short titles and odd spacing", () => {
  const tex = [
    "\\section*{Preface}",
    "\\section *  {Spaced star}",
    "\\section[Short]{A rather long title}",
    "\\section",
    "  {Argument on the next line}",
    "\\subsection{Title that goes",
    "  on over two lines}",
    "\\section\t[Opt] \t{Tabs}",
    "\\addchap{KOMA chapter}",
  ].join("\n");
  const { entries } = parseLatex(tex, "main.tex");
  assert.deepEqual(titles(entries), [
    "section*:Preface@1",
    "section*:Spaced star@2",
    "section:A rather long title@3",
    "section:Argument on the next line@4",
    "subsection:Title that goes on over two lines@6",
    "section:Tabs@8",
    "chapter*:KOMA chapter@9",
  ]);
});

test("LaTeX: comments, verbatim and macro definitions don't count", () => {
  const tex = [
    "% \\section{Commented out}",
    "Text 50\\% done \\section{Real} % \\section{Also a comment}",
    "\\begin{verbatim}",
    "\\section{In verbatim}",
    "\\end{verbatim}",
    "\\begin{lstlisting}",
    "\\chapter{In a listing}",
    "\\end{lstlisting}",
    "\\newcommand{\\mysec}{\\section}",
    "\\renewcommand\\paragraph{x}",
    "\\let\\oldsection\\section",
    "Use \\verb|\\section{X}| and \\verb+\\chapter{Y}+ for headings.",
    "\\section{After}",
  ].join("\n");
  assert.deepEqual(titles(parseLatex(tex, "main.tex").entries), ["section:Real@2", "section:After@13"]);
});

test("LaTeX: \\\\% before a comment is a line break, not an escaped percent", () => {
  assert.equal(blankLatexComments("a\\\\% c\nb"), "a\\\\   \nb");
  assert.equal(blankLatexComments("50\\% x"), "50\\% x");
});

test("LaTeX: titles are cleaned of markup", () => {
  assert.equal(cleanLatexTitle("The \\emph{big} picture\\footnote{see \\cite{x}}"), "The big picture");
  assert.equal(cleanLatexTitle("Results~and \\textbf{Discussion}\\label{sec:res}"), "Results and Discussion");
  assert.equal(cleanLatexTitle("Using \\LaTeX{} \\& Typst"), "Using LaTeX & Typst");
  assert.equal(cleanLatexTitle("Energy $E = mc^2$"), "Energy E = mc^2");
  assert.equal(cleanLatexTitle("Line\\\\break"), "Line break");
  assert.equal(cleanLatexTitle("Über Größen – 😀"), "Über Größen – 😀");
});

test("LaTeX: labels right after or inside a heading belong to it", () => {
  const tex = "\\section{A}\\label{sec:a}\n\\section{B}\n\\label{sec:b}\n\\section{C\\label{sec:c}}\n\\section{D}\nText \\label{eq:x}";
  const { entries } = parseLatex(tex, "main.tex");
  assert.deepEqual(entries.map((e) => e.label), ["sec:a", "sec:b", "sec:c", null]);
});

test("LaTeX: figures and tables with caption and label", () => {
  const tex = [
    "\\begin{figure}[htbp]",
    "  \\centering",
    "  \\includegraphics{x}",
    "  \\caption[Short]{A \\emph{nice} plot}",
    "  \\label{fig:plot}",
    "\\end{figure}",
    "\\begin{table*}",
    "  \\caption{Numbers}\\label{tab:n}",
    "\\end{table*}",
    "\\begin{figure}",
    "\\end{figure}",
  ].join("\n");
  const { entries } = parseLatex(tex, "main.tex");
  assert.deepEqual(
    entries.map((e) => [e.kind, e.title, e.label, e.line, e.level]),
    [["figure", "A nice plot", "fig:plot", 1, FLOAT_LEVEL], ["table", "Numbers", "tab:n", 7, FLOAT_LEVEL], ["figure", "", null, 10, FLOAT_LEVEL]],
  );
});

test("LaTeX: includes are resolved against the main file's folder", () => {
  const tex = "\\input{chapters/intro}\n\\include{chapters/methods.tex}\n\\subfile{appendix}\n\\input chapters/plain\n\\subimport{parts/}{one}\n\\input{../../../outside}";
  const { includes } = parseLatex(tex, "thesis/sub/file.tex", "thesis");
  assert.deepEqual(includes.map((i) => i.candidates[0]), [
    "thesis/chapters/intro.tex",
    "thesis/chapters/methods.tex",
    "thesis/sub/appendix.tex",
    "thesis/chapters/plain.tex",
    "thesis/sub/parts/one.tex",
  ]);
  // The input relative to the including file comes second.
  assert.equal(includes[0].candidates.includes("thesis/sub/chapters/intro.tex"), true);
});

test("joinRel refuses paths that leave the project", () => {
  assert.equal(joinRel("a/b", "../c"), "a/c");
  assert.equal(joinRel("", "../x"), null);
  assert.equal(joinRel("", "./x/./y"), "x/y");
});

test("Outline follows includes in document order, once per file", () => {
  const files = {
    "main.tex": "\\chapter{One}\n\\input{ch/a}\n\\chapter{Two}\n\\include{ch/b}\n\\input{main}\n\\input{missing}",
    "ch/a.tex": "\\section{A1}\n\\input{ch/a}\n\\section{A2}",
    "ch/b.tex": "\\section{B1}",
  };
  const o = buildOutline("main.tex", { text: (p) => files[p] ?? null, exists: (p) => p in files });
  assert.deepEqual(o.entries.map((e) => `${e.file}:${e.title}`), ["main.tex:One", "ch/a.tex:A1", "ch/a.tex:A2", "main.tex:Two", "ch/b.tex:B1"]);
  assert.deepEqual(o.files, ["main.tex", "ch/a.tex", "ch/b.tex"]);
  assert.deepEqual(o.pending, []);
});

test("Outline reports included files whose text isn't loaded yet", () => {
  const o = buildOutline("main.tex", { text: (p) => (p === "main.tex" ? "\\input{ch}" : null), exists: () => true });
  assert.deepEqual(o.pending, ["ch.tex"]);
});

test("Current section: last heading at or before the cursor, across files", () => {
  const files = {
    "main.tex": "\\section{S1}\n\\input{ch}\ntext\n\\section{S3}\n",
    "ch.tex": "intro text\n\\section{S2}\n\\begin{figure}\\caption{F}\\end{figure}\nmore",
  };
  const o = buildOutline("main.tex", { text: (p) => files[p] ?? null, exists: (p) => p in files });
  const at = (f, l, h) => { const i = currentIndex(o, f, l, h); return i < 0 ? null : o.entries[i].title; };
  assert.equal(at("main.tex", 1), "S1");
  assert.equal(at("ch.tex", 1), "S1"); // before the chapter file's first heading
  assert.equal(at("ch.tex", 3), "S2"); // the figure is skipped
  assert.equal(at("ch.tex", 3, false), "F");
  assert.equal(at("main.tex", 3), "S2"); // after the \input
  assert.equal(at("main.tex", 4), "S3");
  assert.equal(at("other.tex", 1), null);
});

test("Nesting by level; figures are leaves", () => {
  const { entries } = parseLatex("\\chapter{C}\n\\section{S}\n\\begin{figure}\\caption{F}\\end{figure}\n\\subsection{SS}\n\\section{T}\n\\chapter{D}", "m.tex");
  const tree = nestOutline(entries);
  const show = (nodes) => nodes.map((n) => n.entry.title + (n.children.length ? `(${show(n.children)})` : "")).join(",");
  assert.equal(show(tree), "C(S(F,SS),T),D");
});

test("Typst: headings, labels, #heading and includes", () => {
  const typ = [
    "= Introduction <intro>",
    "Some text with == inside.",
    "== Background",
    "  === Indented *bold* heading",
    "// = Commented",
    "```",
    "= In raw block",
    "```",
    "#heading(level: 2)[From a function]",
    "#heading(level: 1, outlined: false)[Hidden]",
    '#include "chapters/two.typ"',
    "= Link to https://example.org",
    "#figure(",
    "  image(\"x.png\"),",
    "  caption: [A *figure*],",
    ") <fig:x>",
    "#figure(table(columns: 2)[a][b], caption: [Data])",
  ].join("\n");
  const p = parseTypst(typ, "main.typ");
  assert.deepEqual(titles(p.entries), [
    "heading:Introduction@1",
    "heading:Background@3",
    "heading:Indented bold heading@4",
    "heading:From a function@9",
    "heading*:Hidden@10",
    "heading:Link to https://example.org@12",
    "figure:A figure@13",
    "table:Data@17",
  ]);
  assert.deepEqual(p.entries.map((e) => e.level).slice(0, 5), [1, 2, 3, 2, 1]);
  assert.equal(p.entries[0].label, "intro");
  assert.equal(p.entries[6].label, "fig:x");
  assert.deepEqual(p.includes.map((i) => i.candidates[0]), ["chapters/two.typ"]);
});

test("CRLF line endings and non-ASCII titles", () => {
  const tex = "\\section{Größenordnung}\r\n\\label{sec:größe}\r\n\\subsection{Emoji 🎉 test}\r\n";
  const { entries } = parseLatex(tex, "kapitel/einführung.tex");
  assert.deepEqual(titles(entries), ["section:Größenordnung@1", "subsection:Emoji 🎉 test@3"]);
  assert.equal(entries[0].label, "sec:größe");
  const typ = parseTypst("= Über\r\n== Ä 😀\r\n", "ü.typ");
  assert.deepEqual(titles(typ.entries), ["heading:Über@1", "heading:Ä 😀@2"]);
});

test("Large files parse quickly", () => {
  const lines = [];
  for (let i = 0; i < 5000; i++) lines.push(i % 50 === 0 ? `\\section{Section ${i}}` : `Some text with $x_${i}$ and a \\cite{k${i}} % comment`);
  const text = lines.join("\n");
  const t0 = performance.now();
  const { entries } = parseLatex(text, "big.tex");
  const ms = performance.now() - t0;
  assert.equal(entries.length, 100);
  assert.ok(ms < 100, `took ${ms} ms`);
});

test("Unclosed titles don't swallow the document", () => {
  const { entries } = parseLatex("\\section{Unclosed\n\nParagraph\n\\section{Next}", "m.tex");
  assert.deepEqual(titles(entries), ["section:Next@4"]);
});
