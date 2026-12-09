// node --test scripts/
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { applyListingDetails, applyReleaseNotes, listingDetails, notesFromSubjects, toStoreText, whatsNewSection } from "./release-notes.mjs";

test("commit subjects become bullets without merges, version bumps or duplicates", () => {
  const notes = notesFromSubjects([
    "Icons for the Files and Git tabs",
    "Merge pull request #34 from nicolasasauer/x",
    "Release 0.1.8",
    "",
    "Icons for the Files and Git tabs",
    "Calmer auto-compile",
  ]);
  assert.equal(notes, "- Icons for the Files and Git tabs\n- Calmer auto-compile");
});

test("dependency updates and internal work stay out of the notes", () => {
  const notes = notesFromSubjects([
    "Bump zip from 2.6.1 to 9.9.0 in /src-tauri",
    "Bump the actions group with 8 updates",
    "Dependabot: leave ureq 3 alone while Typst brings ureq 2",
    "serde_json 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650)",
    "windows-sys 0.101: enable Win32_System_SystemServices for the sandbox",
    "Update Tauri to 2.13 with its npm packages; fix the audit",
    "Update pdf.js to 6.5 (advisory GHSA-hq66-cqwq-w95j)",
    "ffi: version 0.5.0, git_resolve_conflict takes a resolution as on main",
    "Core: build without Tauri and offer the commands as a C library",
    "Mobile: an experimental Flutter shell around the core",
    "Release: make the draft once, before the parallel builds",
    "Store listing: drop 'Overleaf' search term (Store policy 10.1.3)",
    "Project: security policy, issue and PR templates, dependency updates",
    "Format the Resolution enum with rustfmt",
    "File menu: recent projects in the menu bar, one File menu at a time",
    "Zotero: live search in citation completion and .bib sync",
    "Problems: trace errors to the project and offer one-click fixes",
  ]);
  assert.equal(
    notes,
    "- File menu: recent projects in the menu bar, one File menu at a time\n" +
      "- Zotero: live search in citation completion and .bib sync\n" +
      "- Problems: trace errors to the project and offer one-click fixes",
  );
});

test("the What's new section is read up to the next heading", () => {
  const body = "## What's new\n\n- One\n- Two\n\n## Download\n\nGet it below.";
  assert.equal(whatsNewSection(body), "- One\n- Two");
  assert.equal(whatsNewSection("## What's New\r\n- Only\r\n"), "- Only");
  assert.equal(whatsNewSection("Just downloads."), "");
  assert.equal(whatsNewSection(null), "");
});

test("the Store gets plain text with bullets", () => {
  assert.equal(toStoreText("- **Bold** item\n* [Link](https://x.y) and `code`"), "• Bold item\n• Link and code");
});

test("long notes are cut at a whole line and stay within the Store limit", () => {
  const md = Array.from({ length: 100 }, (_, i) => `- Change number ${i} with some words`).join("\n");
  const text = toStoreText(md);
  assert.ok(text.length <= 1500);
  assert.ok(text.endsWith("\n…"));
  assert.match(text.split("\n").at(-2), /^• Change number \d+ with some words$/);
});

test("What's new is set in every language of the submission", () => {
  const submission = {
    listings: {
      "en-us": { baseListing: { description: "A", releaseNotes: "old" } },
      "de-de": { baseListing: { description: "B" } },
    },
  };
  assert.deepEqual(applyReleaseNotes(submission, "new"), ["en-us", "de-de"]);
  assert.equal(submission.listings["en-us"].baseListing.releaseNotes, "new");
  assert.equal(submission.listings["de-de"].baseListing.releaseNotes, "new");
  assert.equal(submission.listings["en-us"].baseListing.description, "A");
});

test("search terms and certification notes come from docs/store-listing.md", () => {
  const { keywords, notes } = listingDetails(readFileSync(new URL("../docs/store-listing.md", import.meta.url), "utf8"));
  for (const terms of [keywords.en, keywords.de]) {
    assert.equal(terms.length, 7);
    // Store policy 10.1.3: no other products' names.
    assert.ok(!terms.some((t) => /overleaf/i.test(t)), terms.join(", "));
  }
  assert.match(notes, /runFullTrust/);
  assert.ok(!notes.includes(">"));
  assert.ok(notes.length <= 2000);
});

test("search terms go to the matching language, notes to the submission", () => {
  const submission = {
    listings: {
      "en-us": { baseListing: { keywords: ["Overleaf"] } },
      "de-de": { baseListing: { keywords: ["Overleaf"] } },
      "fr-fr": { baseListing: { keywords: ["LaTeX"] } },
    },
  };
  const changed = applyListingDetails(submission, { keywords: { en: ["LaTeX", "TeX"], de: ["LaTeX Editor"] }, notes: "Test it." });
  assert.deepEqual(changed, ["en-us", "de-de"]);
  assert.deepEqual(submission.listings["en-us"].baseListing.keywords, ["LaTeX", "TeX"]);
  assert.deepEqual(submission.listings["de-de"].baseListing.keywords, ["LaTeX Editor"]);
  assert.deepEqual(submission.listings["fr-fr"].baseListing.keywords, ["LaTeX"]);
  assert.equal(submission.notesForCertification, "Test it.");
});
