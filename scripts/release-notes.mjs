#!/usr/bin/env node
// "What's new" for a release: written into the GitHub release, then copied into
// the Microsoft Store listing ("What's new in this version").
//
//   node scripts/release-notes.mjs from-git <tag>
//       Markdown list of the commits since the previous tag (for the release body).
//   node scripts/release-notes.mjs store <tag>
//       Reads the "## What's new" section of the published GitHub release <tag> (so
//       edits made to the draft count) and puts it into the pending Store submission
//       of every language. Needs AZURE_AD_TENANT_ID, AZURE_AD_CLIENT_ID,
//       AZURE_AD_CLIENT_SECRET, MSSTORE_PRODUCT_ID and the gh CLI.
//       It also sets the listing texts (short title, short description, description,
//       features, screenshot captions), the search terms and the notes for
//       certification from docs/store-listing.md (a new submission starts from the
//       last published one).
//       With --commit, it then sends the submission to certification.

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const HEADING = "## What's new";
/** The Store's limit for "What's new in this version". */
export const STORE_LIMIT = 1500;

/**
 * Commit subjects that mean nothing to someone using the app: merges, releases,
 * dependency updates and work on the build, CI, Store or the experimental cores.
 * The notes end up in the GitHub release and the Store's "What's new".
 */
const NOISE = [
  /^Merge (pull request|branch|remote-tracking)/i,
  /^Release v?\d+\.\d+\.\d+/i,
  /^Bump /i, // Dependabot
  /^Update \S+ to v?\d/i, // "Update pdf.js to 6.5", "Update Tauri to 2.13 …"
  /^[\w.-]+ v?\d+(\.\d+)+\b/, // "serde_json 1.0.157 (…)", "windows-sys 0.101: …"
  /\b(RUSTSEC|GHSA)-/i,
  /\b(rustfmt|clippy|cargo fmt)\b/i,
  /^(core|ffi|mobile|ci|release|store( listing)?|project|dependabot|deps|build|chore|tests?|docs?)\s*:/i,
];

/** Commit subjects → markdown bullets, without merges, version bumps and noise. */
export function notesFromSubjects(subjects) {
  const keep = subjects
    .map((s) => s.trim())
    .filter((s) => s && !NOISE.some((re) => re.test(s)));
  return [...new Set(keep)].map((s) => `- ${s}`).join("\n");
}

/** The text under "## What's new" in a release body, up to the next heading of the same level. */
export function whatsNewSection(body) {
  const lines = (body ?? "").replace(/\r\n/g, "\n").split("\n");
  const start = lines.findIndex((l) => l.trim().toLowerCase() === HEADING.toLowerCase());
  if (start < 0) return "";
  const rest = lines.slice(start + 1);
  const end = rest.findIndex((l) => /^#{1,2}\s/.test(l));
  return (end < 0 ? rest : rest.slice(0, end)).join("\n").trim();
}

/** Markdown → the Store's plain text: bullets as "•", no emphasis or link syntax, within the limit. */
export function toStoreText(markdown, limit = STORE_LIMIT) {
  const text = markdown
    .split("\n")
    .map((l) => l.replace(/^\s*[-*+]\s+/, "• "))
    .map((l) => l.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1").replace(/(\*\*|__|`)/g, ""))
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
  if (text.length <= limit) return text;
  // Cut at a whole line so no bullet ends mid-sentence.
  const cut = text.slice(0, limit - 2);
  return cut.slice(0, Math.max(cut.lastIndexOf("\n"), 0)).trimEnd() + "\n…";
}

/** Sets "What's new" in every language of a Store submission; returns the languages changed. */
export function applyReleaseNotes(submission, text) {
  const changed = [];
  for (const [lang, listing] of Object.entries(submission.listings ?? {})) {
    if (!listing?.baseListing) continue;
    listing.baseListing.releaseNotes = text;
    changed.push(lang);
  }
  return changed;
}

// --- Listing details kept in docs/store-listing.md -----------------------------
// msstore publish replaces a draft submission with a copy of the last published one,
// so fixes made by hand in Partner Center would be lost: the release sets them again.

const LISTING_DOC = fileURLToPath(new URL("../docs/store-listing.md", import.meta.url));

/** The backticked terms after a "**<label>**…:" line, e.g. the search terms. */
function termsAfter(doc, label) {
  const line = doc.split("\n").find((l) => l.startsWith(`**${label}`));
  return line ? [...line.matchAll(/`([^`]+)`/g)].map((m) => m[1]) : [];
}

/** The Store's limits for the listing texts. */
export const LISTING_LIMITS = { shortTitle: 50, shortDescription: 1000, description: 10000, feature: 200, features: 20, caption: 200 };

/** Store text has no markdown: drop emphasis and link syntax. */
const plain = (s) => s.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1").replace(/(\*\*|__|`)/g, "").trim();

/** The lines of one "## …" section of the doc whose heading matches. */
function section(lines, heading) {
  const start = lines.findIndex((l) => l.startsWith("## ") && heading.test(l));
  if (start < 0) return [];
  const rest = lines.slice(start + 1);
  const end = rest.findIndex((l) => /^#{1,2}\s/.test(l));
  return end < 0 ? rest : rest.slice(0, end);
}

/** Index of the "**<label>…" line in a section (exact label, so "Description" ≠ "Short description"). */
function labelLine(lines, label) {
  return lines.findIndex((l) => new RegExp(`^\\*\\*${label}\\b[^*]*\\*\\*`, "i").test(l));
}

/** The quoted paragraphs under a label, as plain text with blank lines between paragraphs. */
function quoteAfter(lines, label) {
  const i = labelLine(lines, label);
  if (i < 0) return "";
  const out = [];
  for (const l of lines.slice(i + 1)) {
    if (l.startsWith(">")) out.push(l.replace(/^>\s?/, ""));
    else if (out.length && l.trim()) break;
  }
  return plain(out.join("\n").replace(/\n{3,}/g, "\n\n"));
}

/** The text of the first `backticked` value on a label's line. */
function codeOn(lines, label) {
  const i = labelLine(lines, label);
  return i < 0 ? "" : (lines[i].match(/`([^`]+)`/)?.[1] ?? "");
}

/** The numbered list under a label. */
function numberedAfter(lines, label) {
  const i = labelLine(lines, label);
  if (i < 0) return [];
  const out = [];
  for (const l of lines.slice(i + 1)) {
    const m = l.match(/^\d+\.\s+(.*)$/);
    if (m) out.push(plain(m[1]));
    else if (out.length && l.trim()) break;
  }
  return out;
}

/**
 * Listing texts per language prefix from store-listing.md: short title, short
 * description, description, features and screenshot captions by file name.
 */
export function listingTexts(doc) {
  const lines = doc.replace(/\r\n/g, "\n").split("\n");
  const en = section(lines, /\(en-us\)/i);
  const de = section(lines, /\(de-de/i);

  // English captions: the "| `file.png` | caption |" table; German ones follow its order.
  const files = [];
  const enCaptions = {};
  for (const l of en) {
    const m = l.match(/^\|\s*`([^`]+\.png)`\s*\|\s*(.+?)\s*\|\s*$/);
    if (m) {
      files.push(m[1]);
      enCaptions[m[1]] = plain(m[2]);
    }
  }
  const deCaptions = {};
  const deLine = de.find((l) => l.startsWith("**Screenshot-Beschriftungen")) ?? "";
  for (const m of deLine.matchAll(/(\d+)\s*„([^“]+)“/g)) {
    const file = files[Number(m[1]) - 1];
    if (file) deCaptions[file] = plain(m[2]);
  }

  return {
    en: {
      shortTitle: codeOn(en, "Short title"),
      shortDescription: quoteAfter(en, "Short description"),
      description: quoteAfter(en, "Description"),
      features: numberedAfter(en, "Product features"),
      captions: enCaptions,
    },
    de: {
      shortTitle: codeOn(de, "Short title"),
      shortDescription: quoteAfter(de, "Short description"),
      description: quoteAfter(de, "Description"),
      features: numberedAfter(de, "Produktfeatures"),
      captions: deCaptions,
    },
  };
}

/** Problems with listing texts against the Store's limits (empty when fine). */
export function listingProblems(texts) {
  const L = LISTING_LIMITS;
  const problems = [];
  for (const [lang, t] of Object.entries(texts)) {
    if (!t.description) problems.push(`${lang}: no description`);
    if (t.shortTitle.length > L.shortTitle) problems.push(`${lang}: short title over ${L.shortTitle}`);
    if (t.shortDescription.length > L.shortDescription) problems.push(`${lang}: short description over ${L.shortDescription}`);
    if (t.description.length > L.description) problems.push(`${lang}: description over ${L.description}`);
    if (t.features.length > L.features) problems.push(`${lang}: more than ${L.features} features`);
    for (const f of t.features) if (f.length > L.feature) problems.push(`${lang}: feature over ${L.feature}: ${f.slice(0, 40)}…`);
    for (const c of Object.values(t.captions)) if (c.length > L.caption) problems.push(`${lang}: caption over ${L.caption}: ${c.slice(0, 40)}…`);
  }
  return problems;
}

/**
 * Puts the listing texts into a submission, by language prefix. Screenshot captions
 * go to the screenshots whose file name matches a file of the doc's table; when
 * none match, to the screenshots in order. Returns what was changed, per language.
 */
export function applyListingTexts(submission, texts) {
  const changed = {};
  for (const [lang, listing] of Object.entries(submission.listings ?? {})) {
    const t = texts[lang.toLowerCase().split("-")[0]];
    const base = listing?.baseListing;
    if (!base || !t?.description) continue;
    const done = [];
    if (t.shortTitle) (base.shortTitle = t.shortTitle), done.push("short title");
    if (t.shortDescription) (base.shortDescription = t.shortDescription), done.push("short description");
    base.description = t.description;
    done.push("description");
    if (t.features.length) (base.features = t.features), done.push(`${t.features.length} features`);

    const shots = (base.images ?? []).filter((img) => img.imageType === "Screenshot" && img.fileStatus !== "PendingDelete");
    const files = Object.keys(t.captions);
    let captioned = 0;
    const byName = (img) => files.find((f) => (img.fileName ?? "").toLowerCase().endsWith(f.toLowerCase()));
    if (shots.some(byName)) {
      for (const img of shots) {
        const f = byName(img);
        if (f) (img.description = t.captions[f]), captioned++;
      }
    } else if (shots.length === files.length) {
      shots.forEach((img, i) => ((img.description = t.captions[files[i]]), captioned++));
    }
    if (captioned) done.push(`${captioned} captions`);
    changed[lang] = done;
  }
  return changed;
}

/** Search terms per language prefix and the notes for certification, from store-listing.md. */
export function listingDetails(doc) {
  doc = doc.replace(/\r\n/g, "\n");
  const keywords = { en: termsAfter(doc, "Search terms"), de: termsAfter(doc, "Suchbegriffe") };
  const lines = doc.split("\n");
  const start = lines.findIndex((l) => /^## .*Notes for certification/i.test(l));
  let notes = "";
  if (start >= 0) {
    const rest = lines.slice(start + 1);
    const end = rest.findIndex((l) => /^#{1,2}\s/.test(l));
    notes = (end < 0 ? rest : rest.slice(0, end))
      .filter((l) => l.startsWith(">"))
      .map((l) => l.replace(/^>\s?/, ""))
      .join("\n")
      .trim();
  }
  return { keywords, notes };
}

/** Puts the search terms (by language prefix, e.g. "de" for "de-de") and the certification notes into a submission. */
export function applyListingDetails(submission, { keywords, notes }) {
  const changed = [];
  for (const [lang, listing] of Object.entries(submission.listings ?? {})) {
    const terms = keywords[lang.toLowerCase().split("-")[0]];
    if (!listing?.baseListing || !terms?.length) continue;
    listing.baseListing.keywords = terms.slice(0, 7);
    changed.push(lang);
  }
  if (notes) submission.notesForCertification = notes;
  return changed;
}

// --- Store submission API (the same one the msstore CLI uses) ------------------

const API = "https://manage.devcenter.microsoft.com/v1.0/my";

async function token(env) {
  const res = await fetch(`https://login.microsoftonline.com/${env.AZURE_AD_TENANT_ID}/oauth2/token`, {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({
      grant_type: "client_credentials",
      client_id: env.AZURE_AD_CLIENT_ID,
      client_secret: env.AZURE_AD_CLIENT_SECRET,
      resource: "https://manage.devcenter.microsoft.com",
    }),
  });
  if (!res.ok) throw new Error(`Sign-in failed: ${res.status} ${await res.text()}`);
  return (await res.json()).access_token;
}

async function api(auth, method, path, body) {
  const res = await fetch(`${API}${path}`, {
    method,
    headers: { Authorization: `Bearer ${auth}`, "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  if (!res.ok) throw new Error(`${method} ${path}: ${res.status} ${text}`);
  return text ? JSON.parse(text) : {};
}

async function store(tag, commit, env = process.env) {
  for (const k of ["AZURE_AD_TENANT_ID", "AZURE_AD_CLIENT_ID", "AZURE_AD_CLIENT_SECRET", "MSSTORE_PRODUCT_ID"]) {
    if (!env[k]) throw new Error(`${k} is not set.`);
  }
  const app = env.MSSTORE_PRODUCT_ID;
  const auth = await token(env);
  const pending = (await api(auth, "GET", `/applications/${app}`)).pendingApplicationSubmission;
  if (!pending?.id) throw new Error("No pending submission. Upload the package first (msstore publish --noCommit).");
  const path = `/applications/${app}/submissions/${pending.id}`;

  // Listing texts, search terms and certification notes from docs/store-listing.md:
  // without them a fresh submission repeats whatever the last published one had,
  // and the doc is where the listing is kept up to date.
  try {
    const doc = readFileSync(LISTING_DOC, "utf8");
    const details = listingDetails(doc);
    const texts = listingTexts(doc);
    const problems = listingProblems(texts);
    const submission = await api(auth, "GET", path);
    const langs = applyListingDetails(submission, details);
    if (problems.length) {
      console.log(`::warning::Listing texts not set, docs/store-listing.md has problems: ${problems.join("; ")}`);
    } else {
      for (const [lang, done] of Object.entries(applyListingTexts(submission, texts))) console.log(`${lang}: ${done.join(", ")} set.`);
    }
    await api(auth, "PUT", path, submission);
    console.log(`Search terms set for ${langs.join(", ") || "no language"}; notes for certification ${details.notes ? "set" : "unchanged"}.`);
  } catch (e) {
    console.log(`::warning::Couldn't set listing texts / search terms / certification notes: ${e.message}`);
  }

  // The notes are a nice-to-have: if they fail, the update still goes out.
  try {
    const body = execFileSync("gh", ["release", "view", tag, "--json", "body", "--jq", ".body"], { encoding: "utf8" });
    const notes = toStoreText(whatsNewSection(body));
    if (notes) {
      const submission = await api(auth, "GET", path);
      const langs = applyReleaseNotes(submission, notes);
      await api(auth, "PUT", path, submission);
      console.log(`What's new set for ${langs.join(", ") || "no language"}:\n${notes}`);
    } else {
      console.log(`Release ${tag} has no "${HEADING}" section; the Store keeps the previous text.`);
    }
  } catch (e) {
    console.log(`::warning::Couldn't set What's new in the Store: ${e.message}`);
  }

  if (commit) {
    await api(auth, "POST", `${path}/commit`);
    console.log("Submitted for certification.");
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [cmd, tag, ...flags] = process.argv.slice(2);
  try {
    if (cmd === "from-git" && tag) {
      let range = tag;
      try {
        const previous = execFileSync("git", ["describe", "--tags", "--abbrev=0", `${tag}^`], { encoding: "utf8" }).trim();
        range = `${previous}..${tag}`;
      } catch {
        // No earlier tag: every commit up to this one.
      }
      const log = execFileSync("git", ["log", "--no-merges", "--format=%s", range], { encoding: "utf8" });
      console.log(notesFromSubjects(log.split("\n").reverse()));
    } else if (cmd === "store" && tag) {
      await store(tag, flags.includes("--commit"));
    } else {
      console.error("Usage: node scripts/release-notes.mjs from-git <tag> | store <tag> [--commit]");
      process.exit(1);
    }
  } catch (e) {
    console.error(e.message);
    process.exit(1);
  }
}
