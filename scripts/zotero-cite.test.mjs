// node --test scripts/
// Text inserted for references picked in Zotero (src/lib/latex/zoteroCite.ts).
import { test } from "node:test";
import assert from "node:assert/strict";
import { formatCitation, insideCiteKeys, missingKeys } from "../src/lib/latex/zoteroCite.ts";

const pick = (citationKey, more = {}) => ({ citationKey, locator: null, label: null, prefix: null, suffix: null, suppressAuthor: false, ...more });
const tex = (picks, before = "", after = "") => formatCitation(picks, { typst: false, before, after });
const typ = (picks, before = "", after = "") => formatCitation(picks, { typst: true, before, after });

test("nothing picked, nothing inserted", () => {
  assert.equal(tex([]), "");
  assert.equal(typ([]), "");
});

test("LaTeX: plain picks share one \\cite", () => {
  assert.equal(tex([pick("knuth84"), pick("lamport94")], "As shown "), "\\cite{knuth84,lamport94}");
  assert.equal(tex([pick("knuth84")], "As shown by Knuth"), "~\\cite{knuth84}");
  assert.equal(tex([pick("knuth84")], "(see "), "\\cite{knuth84}");
});

test("LaTeX: prefix, locator and suffix become pre- and postnotes", () => {
  assert.equal(tex([pick("knuth84", { locator: "12", label: "page" })]), "\\cite[p. 12]{knuth84}");
  assert.equal(tex([pick("knuth84", { prefix: "see" })]), "\\cite[see][]{knuth84}");
  assert.equal(tex([pick("knuth84", { prefix: "see", locator: "3", label: "chapter", suffix: "for details" })]), "\\cite[see][ch. 3 for details]{knuth84}");
  assert.equal(tex([pick("a", { locator: "1" }), pick("b")]), "\\cite[p. 1]{a}, \\cite{b}");
});

test("LaTeX: inside a \\cite only the keys are added", () => {
  assert.ok(insideCiteKeys("text \\cite{"));
  assert.ok(insideCiteKeys("\\parencite[see][12]{knuth84,"));
  assert.ok(insideCiteKeys("\\citet*{a"));
  assert.ok(!insideCiteKeys("\\cite{a} and "));
  assert.ok(!insideCiteKeys("\\ref{"));
  assert.equal(tex([pick("a"), pick("b")], "\\cite{"), "a,b");
  assert.equal(tex([pick("b")], "\\cite{a"), ",b");
  assert.equal(tex([pick("b")], "\\autocite{a, "), "b");
});

test("Typst: @key with supplement, label() for unusual keys", () => {
  assert.equal(typ([pick("knuth84"), pick("lamport94")], "", ""), "@knuth84 @lamport94");
  assert.equal(typ([pick("knuth84")], "as shown by Knuth", "."), " @knuth84");
  assert.equal(typ([pick("knuth84")], "", "and more"), "@knuth84 ");
  assert.equal(typ([pick("knuth84", { locator: "12", label: "page" })]), "@knuth84[p. 12]");
  assert.equal(typ([pick("knuth84", { suppressAuthor: true })]), '#cite(<knuth84>, form: "year")');
  assert.equal(typ([pick("Müller/2020", { locator: "4" })]), '#cite(label("Müller/2020"), supplement: "p. 4")');
  // A trailing dot would end the reference early in markup.
  assert.equal(typ([pick("etal.")]), "#cite(<etal.>)");
});

test("missing keys", () => {
  assert.deepEqual(missingKeys([pick("a"), pick("b"), pick("a")], ["b", "c"]), ["a"]);
});

test("LaTeX: a hostile key or note can't become code in the document", () => {
  assert.equal(tex([pick("x}\\input{/etc/passwd}\\cite{y")]), "\\cite{xinput/etc/passwdcitey}");
  assert.equal(tex([pick("a b,c%d")]), "\\cite{abcd}");
  assert.equal(tex([pick("{}")]), "", "nothing left of the key: nothing inserted");
  assert.equal(tex([pick("k", { suffix: "]{\\write18{rm -rf ~}}" })]), "\\cite[{]write18rm -rf ~}]{k}");
  assert.equal(tex([pick("k", { prefix: "see [1]" })]), "\\cite[{see [1]}][]{k}");
  // Ordinary keys from Better BibTeX stay as they are.
  assert.equal(tex([pick("Müller_2020:Über-Sicht.v2")]), "\\cite{Müller_2020:Über-Sicht.v2}");
});
