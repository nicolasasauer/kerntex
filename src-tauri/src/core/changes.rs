//! What changed in a project since the last commit, as a short list of facts
//! ("“Methods” revised", "figure “Setup” added", "smith2021 cited"), and the
//! rule-based commit message built from them.
//!
//! Plain text in, facts out: no Git and no disk here. `git.rs` gathers the old
//! and new text of each changed file. The facts say what changed in the words
//! a writer would use, not in lines, so they can also be the input for an
//! optional local language model later (#26).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;

use super::git::ChangeKind;

/// Longest commit message subject.
const MAX_SUBJECT: usize = 72;
/// Largest LCS table (cells) for line and word diffs; bigger changes count as one block.
const MAX_CELLS: usize = 1_000_000;

/// One changed file, with the text of both versions where there is one
/// (`None`: the file doesn't exist on that side, or isn't text we read).
#[derive(Debug, Clone)]
pub struct FileChange {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    /// Project-relative path.
    pub file: String,
    /// Heading of the section the change is in; `None` for text before the first heading or the whole file.
    pub section: Option<String>,
    pub what: What,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Removed,
    Updated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    /// Many words changed.
    Revise,
    /// Mostly text added.
    Extend,
    /// Mostly text removed.
    Shorten,
    /// A few words.
    Edit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatKind {
    Figure,
    Table,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileClass {
    Document,
    Image,
    Bibliography,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub key: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    SectionAdded,
    SectionRemoved,
    SectionRenamed {
        from: String,
    },
    /// Same title, other markup in the heading line (`\section{\emph{X}}`).
    HeadingFormat,
    /// `examples`: the first few changes, e.g. `“and” → “an”`, `+“strongly”`.
    Prose {
        verb: Verb,
        added: usize,
        removed: usize,
        examples: Vec<String>,
    },
    /// Only small corrections: misspelled words, case, punctuation.
    Typos {
        count: usize,
        examples: Vec<String>,
    },
    /// Same words, other line breaks or spacing.
    Reformat,
    /// Same words, now in math or other markup (`F` → `$F$`).
    Markup,
    Comments,
    Float {
        float: FloatKind,
        change: Change,
        name: Option<String>,
    },
    Math {
        change: Change,
        count: usize,
    },
    Citations {
        change: Change,
        keys: Vec<String>,
    },
    Packages {
        change: Change,
        names: Vec<String>,
    },
    /// The LaTeX preamble or Typst `#set`/`#show`/`#import` rules, other than packages.
    /// `commands`: what was changed (`geometry options`, `hypersetup`, `page`);
    /// `lines`: short before → after excerpts.
    Preamble {
        commands: Vec<String>,
        lines: Vec<String>,
    },
    References {
        change: Change,
        entries: Vec<Reference>,
    },
    /// `\input`, `\include` or Typst `#include` of another file (its name without extension).
    Includes {
        change: Change,
        files: Vec<String>,
    },
    File {
        change: Change,
        class: FileClass,
    },
    FileRenamed {
        from: String,
    },
}

// ---------- Facts ----------

/// The facts for a set of changed files, in file order.
pub fn analyse(files: &[FileChange]) -> Vec<Fact> {
    let mut out = Vec::new();
    for f in files {
        let class = class_of(&f.path);
        let file = |what| Fact { file: f.path.clone(), section: None, what };
        match f.kind {
            ChangeKind::Conflicted => {}
            ChangeKind::Added | ChangeKind::Untracked => out.push(file(What::File { change: Change::Added, class })),
            ChangeKind::Deleted => out.push(file(What::File { change: Change::Removed, class })),
            ChangeKind::Modified | ChangeKind::Renamed => {
                if let (ChangeKind::Renamed, Some(from)) = (f.kind, &f.old_path) {
                    out.push(file(What::FileRenamed { from: from.clone() }));
                }
                let start = out.len();
                match (class, &f.old, &f.new) {
                    (_, Some(o), Some(n)) if o == n => {}
                    (FileClass::Document, Some(o), Some(n)) => document(&f.path, o, n, &mut out),
                    (FileClass::Bibliography, Some(o), Some(n)) => bibliography(&f.path, o, n, &mut out),
                    _ if f.kind == ChangeKind::Modified => out.push(file(What::File { change: Change::Updated, class })),
                    _ => {}
                }
                if out.len() == start && f.kind == ChangeKind::Modified && f.old != f.new {
                    out.push(file(What::File { change: Change::Updated, class }));
                }
            }
        }
    }
    out
}

pub fn class_of(path: &str) -> FileClass {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "tex" | "typ" | "ltx" => FileClass::Document,
        "bib" => FileClass::Bibliography,
        "png" | "jpg" | "jpeg" | "pdf" | "svg" | "eps" | "gif" | "webp" | "tif" | "tiff" | "bmp" => FileClass::Image,
        _ => FileClass::Other,
    }
}

/// Whether [`analyse`] wants the text of this file.
pub fn wants_text(path: &str) -> bool {
    matches!(class_of(path), FileClass::Document | FileClass::Bibliography)
}

fn is_typst(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".typ")
}

struct Section {
    title: Option<String>,
    /// The heading line as written.
    line: String,
    body: String,
}

/// The LaTeX preamble (empty for Typst and for files without `\begin{document}`)
/// and the sections, each starting at a heading; the first one holds the text
/// before the first heading.
fn split(text: &str, typst: bool) -> (String, Vec<Section>) {
    let lines: Vec<&str> = text.lines().collect();
    let begin = if typst { None } else { lines.iter().position(|l| l.trim_start().starts_with("\\begin{document}")) };
    let (preamble, body) = match begin {
        Some(i) => (lines[..i].join("\n"), &lines[i + 1..]),
        // A file of settings loaded with \input{preamble}: all preamble.
        None if !typst && is_preamble_file(text) => (text.to_string(), &lines[..0]),
        None => (String::new(), &lines[..]),
    };
    let mut sections = vec![Section { title: None, line: String::new(), body: String::new() }];
    for line in body {
        if let Some(title) = heading(line, typst) {
            sections.push(Section { title: Some(title), line: collapse(line), body: String::new() });
        } else {
            let s = sections.last_mut().unwrap();
            s.body.push_str(line);
            s.body.push('\n');
        }
    }
    (preamble, sections)
}

/// A LaTeX file without `\\begin{document}` that loads packages: settings, not text.
fn is_preamble_file(text: &str) -> bool {
    let t = strip_comments(text, false);
    ["\\usepackage", "\\RequirePackage", "\\documentclass"].iter().any(|c| t.contains(c))
}

fn document(path: &str, old: &str, new: &str, out: &mut Vec<Fact>) {
    let typst = is_typst(path);
    let start = out.len();
    let fact = |section: Option<String>, what| Fact { file: path.to_string(), section, what };
    let (old_pre, old_secs) = split(old, typst);
    let (new_pre, new_secs) = split(new, typst);
    let mut labels = typst_labels(old);
    labels.extend(typst_labels(new));

    // Preamble: packages by name, anything else as one fact.
    if typst {
        let (a, b) = (typst_imports(old), typst_imports(new));
        let updated: Vec<String> = b.iter().filter(|(n, v)| a.get(*n).is_some_and(|o| o != *v)).map(|(n, v)| format!("{n} {v}")).collect();
        let added: Vec<String> = b.keys().filter(|n| !a.contains_key(*n)).cloned().collect();
        let removed: Vec<String> = a.keys().filter(|n| !b.contains_key(*n)).cloned().collect();
        for (change, names) in [(Change::Updated, updated), (Change::Added, added), (Change::Removed, removed)] {
            if !names.is_empty() {
                out.push(fact(None, What::Packages { change, names }));
            }
        }
        let other = |t: &str| settings(t).into_iter().filter(|l| !l.contains("\"@preview/")).collect::<Vec<_>>();
        let (a, b) = (other(old), other(new));
        if a != b {
            let (commands, lines) = setting_changes(&a, &b, |l| {
                // `#set page(…)` → page; `#import "x.typ"` names a file, not a setting.
                let w = l.split_whitespace().nth(1)?;
                (!w.starts_with('"')).then(|| w.split(['(', ':', '.']).next().unwrap_or(w).to_string())
            });
            out.push(fact(None, What::Preamble { commands, lines }));
        }
    } else if old_pre != new_pre {
        let (a, b) = (packages(&old_pre), packages(&new_pre));
        let added: Vec<String> = b.difference(&a).cloned().collect();
        let removed: Vec<String> = a.difference(&b).cloned().collect();
        if !added.is_empty() {
            out.push(fact(None, What::Packages { change: Change::Added, names: added }));
        }
        if !removed.is_empty() {
            out.push(fact(None, What::Packages { change: Change::Removed, names: removed }));
        }
        let lines = |t: &str| strip_comments(t, false).lines().map(squeeze).filter(|l| !l.is_empty()).collect::<Vec<_>>();
        let (la, lb) = (lines(&old_pre), lines(&new_pre));
        let (mut commands, excerpts) = setting_changes(&la, &lb, |l| {
            let name: String = l.strip_prefix('\\')?.chars().take_while(char::is_ascii_alphabetic).collect();
            // Packages are their own facts; their options come below.
            (!name.is_empty() && name != "usepackage" && name != "RequirePackage").then_some(name)
        });
        let (oa, ob) = (package_options(&old_pre), package_options(&new_pre));
        for (pkg, opts) in &ob {
            if oa.get(pkg).is_some_and(|o| o != opts) {
                commands.insert(0, format!("{pkg} options"));
            }
        }
        if !commands.is_empty()
            || squeeze(&without_packages(&strip_comments(&old_pre, false))) != squeeze(&without_packages(&strip_comments(&new_pre, false)))
        {
            out.push(fact(None, What::Preamble { commands, lines: excerpts }));
        }
    }

    // Pair sections by title (the n-th “Results” with the n-th “Results”),
    // then pair what's left over by similar text: a renamed section.
    let nth = |secs: &[Section], i: usize| secs[..i].iter().filter(|s| s.title == secs[i].title).count();
    let mut old_used = vec![false; old_secs.len()];
    let mut partner: Vec<Option<usize>> = vec![None; new_secs.len()];
    for j in 0..new_secs.len() {
        let n = nth(&new_secs, j);
        if let Some(i) = (0..old_secs.len()).filter(|&i| old_secs[i].title == new_secs[j].title).nth(n) {
            old_used[i] = true;
            partner[j] = Some(i);
        }
    }
    let mut renamed = vec![false; new_secs.len()];
    for j in 0..new_secs.len() {
        if partner[j].is_some() {
            continue;
        }
        let words_new: BTreeSet<String> = prose_words(&new_secs[j].body, typst).into_iter().collect();
        let best = (0..old_secs.len())
            .filter(|&i| !old_used[i])
            .map(|i| (i, jaccard(&prose_words(&old_secs[i].body, typst).into_iter().collect(), &words_new)))
            .filter(|&(_, s)| s >= 0.5)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let (Some((i, _)), true) = (best, words_new.len() >= 5) {
            old_used[i] = true;
            partner[j] = Some(i);
            renamed[j] = true;
        }
    }

    for (j, s) in new_secs.iter().enumerate() {
        match partner[j] {
            Some(i) => {
                if renamed[j] {
                    let from = old_secs[i].title.clone().unwrap_or_default();
                    out.push(fact(s.title.clone(), What::SectionRenamed { from }));
                } else if s.line != old_secs[i].line {
                    out.push(fact(s.title.clone(), What::HeadingFormat));
                }
                section(path, s.title.clone(), &old_secs[i].body, &s.body, typst, &labels, out);
            }
            None => out.push(fact(s.title.clone(), What::SectionAdded)),
        }
    }
    for (i, s) in old_secs.iter().enumerate() {
        if !old_used[i] && s.title.is_some() {
            out.push(fact(s.title.clone(), What::SectionRemoved));
        }
    }
    // E.g. comments in a file of settings, which has no sections.
    if out.len() == start && squeeze(&strip_comments(old, typst)) == squeeze(&strip_comments(new, typst)) {
        out.push(fact(None, if squeeze(old) == squeeze(new) { What::Reformat } else { What::Comments }));
    }
}

fn section(path: &str, title: Option<String>, old: &str, new: &str, typst: bool, labels: &BTreeSet<String>, out: &mut Vec<Fact>) {
    if old == new {
        return;
    }
    let start = out.len();
    let mut push = |what| out.push(Fact { file: path.to_string(), section: title.clone(), what });

    let p = prose_diff(old, new, typst);
    if p.added + p.removed + p.typos == 0 && p.markup > 0 {
        push(What::Markup);
    } else if p.added + p.removed + p.typos > 0 {
        let verb = p.verb();
        push(if p.only_typos {
            What::Typos { count: p.typos, examples: p.examples }
        } else {
            What::Prose { verb, added: p.added, removed: p.removed, examples: p.examples }
        });
    }

    let (fa, fb) = (floats(old, typst), floats(new, typst));
    for f in &fb {
        match fa.iter().find(|o| o.key == f.key) {
            None => push(What::Float { float: f.kind, change: Change::Added, name: f.name.clone() }),
            Some(o) if o.content != f.content => push(What::Float { float: f.kind, change: Change::Updated, name: f.name.clone() }),
            _ => {}
        }
    }
    for f in fa.iter().filter(|o| !fb.iter().any(|f| f.key == o.key)) {
        push(What::Float { float: f.kind, change: Change::Removed, name: f.name.clone() });
    }

    let (ma, mb) = (math(old, typst), math(new, typst));
    let (added, removed) = (multiset_minus(&mb, &ma), multiset_minus(&ma, &mb));
    if added > 0 || removed > 0 {
        let change = match (added, removed) {
            (_, 0) => Change::Added,
            (0, _) => Change::Removed,
            _ => Change::Updated,
        };
        push(What::Math { change, count: added.max(removed) });
    }

    let (ca, cb) = (citations(old, typst, labels), citations(new, typst, labels));
    let added: Vec<String> = cb.difference(&ca).cloned().collect();
    let removed: Vec<String> = ca.difference(&cb).cloned().collect();
    if !added.is_empty() {
        push(What::Citations { change: Change::Added, keys: added });
    }
    if !removed.is_empty() {
        push(What::Citations { change: Change::Removed, keys: removed });
    }

    let (ia, ib) = (includes(old, typst), includes(new, typst));
    for (change, files) in [(Change::Added, ib.difference(&ia)), (Change::Removed, ia.difference(&ib))] {
        let files: Vec<String> = files.cloned().collect();
        if !files.is_empty() {
            push(What::Includes { change, files });
        }
    }

    // "cite x" already says what a two-word edit around it was.
    if out.len() > start + 1 {
        if let What::Prose { verb: Verb::Edit, added, removed, .. } = out[start].what {
            if added + removed <= 3 {
                out.remove(start);
            }
        }
    }

    if out.len() == start {
        let rules = |t: &str| t.lines().filter(|l| !is_rule_line(l)).collect::<Vec<_>>().join("\n");
        let what = if collapse(old) == collapse(new) {
            What::Reformat
        } else if typst && collapse(&rules(old)) == collapse(&rules(new)) {
            return; // only `#set`/`#show` rules: the preamble fact says so
        } else if collapse(&strip_comments(old, typst)) == collapse(&strip_comments(new, typst)) {
            What::Comments
        } else {
            // Something we don't name, e.g. inline math or a \label.
            What::Prose { verb: Verb::Edit, added: 0, removed: 0, examples: Vec::new() }
        };
        out.push(Fact { file: path.to_string(), section: title, what });
    }
}

// ---------- Prose ----------

struct ProseDiff {
    added: usize,
    removed: usize,
    /// Changes that look like corrections (see [`typo_like`]).
    typos: usize,
    /// Words that left the text for math or markup, or came from there.
    markup: usize,
    only_typos: bool,
    /// The first few changes as short excerpts.
    examples: Vec<String>,
}

impl ProseDiff {
    fn verb(&self) -> Verb {
        let (a, r) = (self.added, self.removed);
        if a >= 20 && r * 5 <= a {
            Verb::Extend
        } else if r >= 20 && a * 5 <= r {
            Verb::Shorten
        } else if a + r >= 40 {
            Verb::Revise
        } else {
            Verb::Edit
        }
    }
}

/// Words added and removed in the running text, line by line and then word by
/// word, so that re-wrapping a paragraph changes nothing.
fn prose_diff(old: &str, new: &str, typst: bool) -> ProseDiff {
    let lines = |t: &str| blank(t, typst).lines().map(|l| words(l, typst)).collect::<Vec<_>>();
    let (a, b) = (lines(old), lines(new));
    let mut d = ProseDiff { added: 0, removed: 0, typos: 0, markup: 0, only_typos: true, examples: Vec::new() };
    let (raw_a, raw_b) = (tokens(&strip_comments(old, typst)), tokens(&strip_comments(new, typst)));
    let (text_a, text_b) = (tokens(&join_lines(&a)), tokens(&join_lines(&b)));
    let n = |m: &BTreeMap<String, usize>, t: &str| m.get(t).copied().unwrap_or(0);
    // `F` → `$F$`: the word left the running text but not the source.
    let moved = |ws: &[&String],
                 from_text: &BTreeMap<String, usize>,
                 to_text: &BTreeMap<String, usize>,
                 from_raw: &BTreeMap<String, usize>,
                 to_raw: &BTreeMap<String, usize>| {
        let ts: Vec<String> = ws.iter().flat_map(|w| tokens(w).into_keys()).collect();
        ts.iter().all(|t| n(to_text, t) < n(from_text, t) && n(to_raw, t) >= n(from_raw, t))
    };
    for (ra, rb) in gaps(&a, &b) {
        let wa: Vec<&String> = a[ra].iter().flatten().collect();
        let wb: Vec<&String> = b[rb].iter().flatten().collect();
        for (x, y) in gaps(&wa, &wb) {
            let (rem, add) = (&wa[x], &wb[y]);
            let count = |ws: &[&String]| ws.iter().filter(|w| !is_punct(w)).count();
            if count(rem) + count(add) > 0
                && !typo_like(rem, add)
                && moved(rem, &text_a, &text_b, &raw_a, &raw_b)
                && moved(add, &text_b, &text_a, &raw_b, &raw_a)
            {
                d.markup += 1;
                continue;
            }
            if typo_like(rem, add) {
                d.typos += 1;
            } else {
                d.only_typos = false;
            }
            d.added += count(add);
            d.removed += count(rem);
            if d.examples.len() < 3 {
                let phrase = |ws: &[&String]| shorten(&join_words(ws), 50);
                d.examples.push(match (rem.is_empty(), add.is_empty()) {
                    (true, _) => format!("+{}", quoted(&phrase(add))),
                    (_, true) => format!("−{}", quoted(&phrase(rem))),
                    _ => format!("{} → {}", quoted(&phrase(rem)), quoted(&phrase(add))),
                });
            }
        }
    }
    if d.typos == 0 {
        d.only_typos = false;
    }
    d
}

/// How often each run of letters and digits occurs in `text`.
fn tokens(text: &str) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for t in text.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()) {
        *m.entry(t.to_string()).or_insert(0) += 1;
    }
    m
}

fn join_lines(lines: &[Vec<String>]) -> String {
    lines.iter().flatten().map(String::as_str).collect::<Vec<_>>().join(" ")
}

/// Words back into text: no space before punctuation.
fn join_words(ws: &[&String]) -> String {
    let mut out = String::new();
    for w in ws {
        if !out.is_empty() && !is_punct(w) {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

fn is_punct(w: &str) -> bool {
    !w.chars().any(char::is_alphanumeric)
}

/// A correction rather than new wording: punctuation, case, or up to two
/// words that differ by a letter or two.
fn typo_like(rem: &[&String], add: &[&String]) -> bool {
    let r: Vec<&&String> = rem.iter().filter(|w| !is_punct(w)).collect();
    let a: Vec<&&String> = add.iter().filter(|w| !is_punct(w)).collect();
    if r.is_empty() && a.is_empty() {
        return true;
    }
    r.len() == a.len() && r.len() <= 2 && r.iter().zip(&a).all(|(x, y)| close(x, y))
}

fn close(a: &str, b: &str) -> bool {
    if a.to_lowercase() == b.to_lowercase() {
        return true;
    }
    if a.chars().chain(b.chars()).any(|c| c.is_ascii_digit()) {
        return false; // BANK1 → BANK2 is a fact, not a typo
    }
    let min = a.chars().count().min(b.chars().count());
    let d = distance(a, b);
    (min >= 3 && d <= 1) || (min >= 6 && d <= 2)
}

/// Edit distance counting a swap of two neighbouring letters as one edit.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let w = b.len() + 1;
    let mut d = vec![0usize; (a.len() + 1) * w];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            d[i * w + j] = if i == 0 {
                j
            } else if j == 0 {
                i
            } else {
                let cost = usize::from(a[i - 1] != b[j - 1]);
                let mut v = (d[(i - 1) * w + j] + 1).min(d[i * w + j - 1] + 1).min(d[(i - 1) * w + j - 1] + cost);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    v = v.min(d[(i - 2) * w + j - 2] + 1);
                }
                v
            };
        }
    }
    d[a.len() * w + b.len()]
}

/// The ranges that differ between `a` and `b`, in order: common start and end
/// are skipped, the middle is aligned by longest common subsequence (or taken
/// as one block when it is too large for that).
fn gaps<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(Range<usize>, Range<usize>)> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (a2, b2) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let (n, m) = (a2.len(), b2.len());
    if n == 0 && m == 0 {
        return Vec::new();
    }
    if n == 0 || m == 0 || n * m > MAX_CELLS {
        return vec![(pre..pre + n, pre..pre + m)];
    }
    let w = m + 1;
    let mut dp = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * w + j] = if a2[i] == b2[j] { dp[(i + 1) * w + j + 1] + 1 } else { dp[(i + 1) * w + j].max(dp[i * w + j + 1]) };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j, mut gi, mut gj) = (0, 0, 0, 0);
    while i < n || j < m {
        if i < n && j < m && a2[i] == b2[j] {
            if gi < i || gj < j {
                out.push((pre + gi..pre + i, pre + gj..pre + j));
            }
            i += 1;
            j += 1;
            (gi, gj) = (i, j);
        } else if j < m && (i == n || dp[i * w + j + 1] >= dp[(i + 1) * w + j]) {
            j += 1;
        } else {
            i += 1;
        }
    }
    if gi < n || gj < m {
        out.push((pre + gi..pre + n, pre + gj..pre + m));
    }
    out
}

fn prose_words(text: &str, typst: bool) -> Vec<String> {
    words(&blank(text, typst), typst).into_iter().filter(|w| !is_punct(w)).map(|w| w.to_lowercase()).collect()
}

fn jaccard(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    let union = a.union(b).count();
    if union == 0 {
        return 0.0;
    }
    a.intersection(b).count() as f64 / union as f64
}

/// LaTeX environments that aren't running text.
const NON_PROSE: &[&str] = &[
    "figure",
    "figure*",
    "wrapfigure",
    "sidewaysfigure",
    "SCfigure",
    "table",
    "table*",
    "wraptable",
    "sidewaystable",
    "tabular",
    "tabular*",
    "tabularx",
    "longtable",
    "equation",
    "equation*",
    "align",
    "align*",
    "gather",
    "gather*",
    "multline",
    "multline*",
    "flalign",
    "flalign*",
    "alignat",
    "alignat*",
    "eqnarray",
    "eqnarray*",
    "displaymath",
    "math",
    "verbatim",
    "Verbatim",
    "lstlisting",
    "minted",
    "tikzpicture",
    "comment",
];
const MATH_ENVS: &[&str] = &[
    "equation",
    "equation*",
    "align",
    "align*",
    "gather",
    "gather*",
    "multline",
    "multline*",
    "flalign",
    "flalign*",
    "alignat",
    "alignat*",
    "eqnarray",
    "eqnarray*",
    "displaymath",
];

/// `text` with everything that isn't running text removed (comments, floats,
/// math, code), keeping the line breaks so lines still line up.
fn blank(text: &str, typst: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let skip = |out: &mut String, s: &str| out.extend(s.chars().filter(|&c| c == '\n'));
    while i < text.len() {
        let rest = &text[i..];
        let c = rest.chars().next().unwrap();
        let escaped = i > 0 && text.as_bytes()[i - 1] == b'\\';
        let jump = if typst {
            if rest.starts_with("//") && !(i > 0 && text.as_bytes()[i - 1] == b':') {
                Some(rest.find('\n').unwrap_or(rest.len()))
            } else if rest.starts_with("/*") {
                Some(rest.find("*/").map_or(rest.len(), |e| e + 2))
            } else if let Some(r) = rest.strip_prefix("```") {
                Some(r.find("```").map_or(rest.len(), |e| e + 6))
            } else if c == '`' {
                rest[1..].find('`').map(|e| e + 2)
            } else if (c == '$') && !escaped {
                rest[1..].find('$').map(|e| e + 2)
            } else if (i == 0 || text.as_bytes()[i - 1] == b'\n') && is_rule_line(rest) {
                Some(rest.find('\n').unwrap_or(rest.len()))
            } else if rest.starts_with("#figure(") || rest.starts_with("#table(") {
                let open = rest.find('(').unwrap();
                matching(rest, open).map(|e| e + 1 + label_after(&rest[e + 1..]))
            } else {
                None
            }
        } else if c == '%' && !escaped {
            Some(rest.find('\n').unwrap_or(rest.len()))
        } else if rest.starts_with("\\begin{") && !escaped {
            env_name(rest).filter(|n| NON_PROSE.contains(&n.as_str())).map(|n| {
                let end = format!("\\end{{{n}}}");
                rest.find(&end).map_or(rest.len(), |e| e + end.len())
            })
        } else if rest.starts_with("\\[") && !escaped {
            Some(rest.find("\\]").map_or(rest.len(), |e| e + 2))
        } else if rest.starts_with("\\(") && !escaped {
            Some(rest.find("\\)").map_or(rest.len(), |e| e + 2))
        } else if rest.starts_with("$$") && !escaped {
            Some(rest[2..].find("$$").map_or(rest.len(), |e| e + 4))
        } else if c == '$' && !escaped {
            rest[1..].find('$').map(|e| e + 2)
        } else {
            None
        };
        match jump {
            Some(n) => {
                skip(&mut out, &rest[..n]);
                i += n.max(1);
            }
            None => {
                out.push(c);
                i += c.len_utf8();
            }
        }
        while !text.is_char_boundary(i) {
            i += 1;
        }
    }
    out
}

/// Typst `#set`, `#show`, `#import`, `#let`, `#include` lines: settings, not text.
fn is_rule_line(rest: &str) -> bool {
    let t = rest.trim_start_matches([' ', '\t']);
    ["#set ", "#show", "#import ", "#let ", "#include "].iter().any(|p| t.starts_with(p))
}

/// What changed between two lists of setting lines: the names `name` finds in
/// the changed lines, and up to two short before → after excerpts.
fn setting_changes(a: &[String], b: &[String], name: impl Fn(&str) -> Option<String>) -> (Vec<String>, Vec<String>) {
    let mut commands = Vec::new();
    let mut lines = Vec::new();
    for (ra, rb) in gaps(a, b) {
        // A changed line inside a multi-line command (`head=0cm,` in
        // `\geometry{…}`) belongs to the command that opened above it.
        // A line that starts a command of its own (`\usepackage{mathptmx}`)
        // is never part of the one above.
        let owner = |v: &[String], i: usize| {
            if v[i].trim_start().starts_with(['\\', '#']) {
                return name(&v[i]);
            }
            (0..=i).rev().find_map(|j| name(&v[j]))
        };
        let names = rb.clone().map(|i| owner(b, i)).chain(ra.clone().map(|i| owner(a, i)));
        for n in names.flatten() {
            if !commands.contains(&n) {
                commands.push(n);
            }
        }
        if lines.len() < 2 {
            let side = |r: Range<usize>, v: &[String]| (r.len() == 1).then(|| v[r.start].clone()).filter(|l| l.chars().count() <= 70);
            match (ra.is_empty(), rb.is_empty(), side(ra.clone(), a), side(rb.clone(), b)) {
                (true, false, _, Some(n)) => lines.push(format!("+{}", quoted(&n))),
                (false, true, Some(o), _) => lines.push(format!("−{}", quoted(&o))),
                (false, false, Some(o), Some(n)) => lines.push(format!("{} → {}", quoted(&o), quoted(&n))),
                _ => {}
            }
        }
    }
    commands.truncate(4);
    (commands, lines)
}

/// Typst packages imported from the package registry: name → version.
fn typst_imports(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut from = 0;
    while let Some(p) = text[from..].find("\"@preview/") {
        let s = from + p + 10;
        from = s;
        let Some(e) = text[s..].find('"') else { break };
        if let Some((name, version)) = text[s..s + e].split_once(':') {
            out.insert(name.to_string(), version.to_string());
        }
    }
    out
}

fn settings(text: &str) -> Vec<String> {
    let mut v: Vec<String> = text.lines().filter(|l| is_rule_line(l)).map(collapse).collect();
    v.sort();
    v
}

/// Length of a Typst `<label>` (with spaces before it) at the start of `s`, or 0.
fn label_after(s: &str) -> usize {
    let t = s.trim_start_matches([' ', '\t']);
    if let Some(r) = t.strip_prefix('<') {
        if let Some(e) = r.find('>') {
            if r[..e].chars().all(is_label_char) && e > 0 {
                return s.len() - t.len() + e + 2;
            }
        }
    }
    0
}

fn is_label_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.')
}

/// The name in `\begin{name}` at the start of `s`.
fn env_name(s: &str) -> Option<String> {
    let r = s.strip_prefix("\\begin{")?;
    Some(r[..r.find('}')?].to_string())
}

/// Index of the bracket that closes the one at `open` (`(`, `[` or `{`).
/// Skips escaped brackets and, for parentheses, strings.
fn matching(s: &str, open: usize) -> Option<usize> {
    let b = s.as_bytes();
    let (o, c) = match b[open] {
        b'(' => (b'(', b')'),
        b'[' => (b'[', b']'),
        b'{' => (b'{', b'}'),
        _ => return None,
    };
    let mut depth = 0;
    let mut in_str = false;
    let mut i = open;
    while i < b.len() {
        let ch = b[i];
        if ch == b'\\' {
            i += 2;
            continue;
        }
        if o == b'(' && ch == b'"' {
            in_str = !in_str;
        } else if !in_str {
            if ch == o {
                depth += 1;
            } else if ch == c {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Commands whose brace arguments are not running text.
fn skips_args(name: &str) -> bool {
    name.to_ascii_lowercase().contains("cite")
        || matches!(
            name,
            "label"
                | "ref"
                | "eqref"
                | "autoref"
                | "cref"
                | "Cref"
                | "pageref"
                | "nameref"
                | "vref"
                | "includegraphics"
                | "input"
                | "include"
                | "begin"
                | "end"
                | "url"
                | "href"
                | "vspace"
                | "hspace"
                | "setlength"
                | "addtolength"
                | "newcommand"
                | "renewcommand"
                | "bibliography"
                | "bibliographystyle"
                | "documentclass"
                | "usepackage"
                | "hypersetup"
                | "graphicspath"
                | "addbibresource"
                | "printbibliography"
                | "pagestyle"
                | "thispagestyle"
                | "setcounter"
                | "color"
                | "textcolor"
        )
}

/// Words and sentence punctuation of one line of running text; commands,
/// citation keys and labels are left out.
fn words(line: &str, typst: bool) -> Vec<String> {
    let ch: Vec<char> = line.chars().collect();
    let n = ch.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let c = ch[i];
        if c.is_alphanumeric() {
            let s = i;
            while i < n && (ch[i].is_alphanumeric() || (matches!(ch[i], '\'' | '’' | '-') && i + 1 < n && ch[i + 1].is_alphanumeric())) {
                i += 1;
            }
            out.push(ch[s..i].iter().collect());
            continue;
        }
        if !typst && c == '\\' {
            i += 1;
            let s = i;
            while i < n && ch[i].is_ascii_alphabetic() {
                i += 1;
            }
            if i == s {
                i += 1; // \\, \%, \& …
                continue;
            }
            let name: String = ch[s..i].iter().collect();
            if i < n && ch[i] == '*' {
                i += 1;
            }
            if skips_args(&name) {
                let max = if name == "href" || name == "textcolor" { 1 } else { usize::MAX };
                let mut groups = 0;
                loop {
                    while i < n && ch[i] == ' ' {
                        i += 1;
                    }
                    if i < n && (ch[i] == '{' || ch[i] == '[') && groups < max {
                        let (o, cl) = if ch[i] == '{' { ('{', '}') } else { ('[', ']') };
                        let mut depth = 0;
                        while i < n {
                            if ch[i] == o {
                                depth += 1;
                            } else if ch[i] == cl {
                                depth -= 1;
                                if depth == 0 {
                                    i += 1;
                                    break;
                                }
                            }
                            i += 1;
                        }
                        if o == '{' {
                            groups += 1;
                        }
                    } else {
                        break;
                    }
                }
            }
            continue;
        }
        if typst && c == '#' {
            i += 1;
            while i < n && (ch[i].is_alphanumeric() || matches!(ch[i], '-' | '_' | '.')) {
                i += 1;
            }
            if i < n && ch[i] == '(' {
                let mut depth = 0;
                while i < n {
                    if ch[i] == '(' {
                        depth += 1;
                    } else if ch[i] == ')' {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    i += 1;
                }
            }
            continue;
        }
        if typst && (c == '@' || c == '<') {
            let s = i + 1;
            let mut j = s;
            while j < n && is_label_char(ch[j]) {
                j += 1;
            }
            if c == '@' {
                while j > s && matches!(ch[j - 1], '.' | ':') {
                    j -= 1;
                }
            }
            if c == '@' && j > s {
                i = j;
                continue;
            }
            if c == '<' && j > s && j < n && ch[j] == '>' {
                i = j + 1;
                continue;
            }
        }
        if matches!(c, '.' | ',' | ';' | ':' | '!' | '?') {
            out.push(c.to_string());
        }
        i += 1;
    }
    out
}

// ---------- Figures, tables, math, citations ----------

struct Float {
    kind: FloatKind,
    /// What identifies it across versions: label, caption or image.
    key: String,
    name: Option<String>,
    content: String,
}

fn floats(text: &str, typst: bool) -> Vec<Float> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let found = if typst {
            rest.starts_with("#figure(").then(|| {
                let end = matching(rest, 7).unwrap_or(rest.len() - 1);
                let inner = &rest[8..end];
                let label_len = label_after(&rest[end + 1..]);
                let label = (label_len > 0).then(|| {
                    let l = rest[end + 1..end + 1 + label_len].trim();
                    l[1..l.len() - 1].to_string()
                });
                let caption = inner.find("caption:").and_then(|c| {
                    let after = &inner[c + 8..];
                    let open = c + 8 + after.find('[')?;
                    (inner[c + 8..open].trim().is_empty()).then_some(())?;
                    let close = matching(inner, open)?;
                    Some(inner[open + 1..close].to_string())
                });
                let kind = if inner.contains("table(") { FloatKind::Table } else { FloatKind::Figure };
                let image = string_arg(inner, "image(");
                (end + 1 + label_len, kind, inner.to_string(), label, caption, image)
            })
        } else {
            env_name(rest)
                .and_then(|name| {
                    let kind = match name.as_str() {
                        "figure" | "figure*" | "wrapfigure" | "sidewaysfigure" | "SCfigure" => FloatKind::Figure,
                        "table" | "table*" | "wraptable" | "sidewaystable" => FloatKind::Table,
                        _ => return None,
                    };
                    Some((name, kind))
                })
                .map(|(name, kind)| {
                    let end_tag = format!("\\end{{{name}}}");
                    let start = 8 + name.len();
                    let end = rest.find(&end_tag).unwrap_or(rest.len());
                    let inner = &rest[start.min(end)..end];
                    let label = command_arg(inner, "label");
                    let caption = command_arg(inner, "caption");
                    let image = command_arg(inner, "includegraphics");
                    ((end + end_tag.len()).min(rest.len()), kind, inner.to_string(), label, caption, image)
                })
        };
        match found {
            Some((len, kind, inner, label, caption, image)) => {
                let caption = caption.map(|c| words(&c, typst).join(" ")).map(|c| tidy(&c)).filter(|c| !c.is_empty());
                let image = image.map(|p| file_name(&p).rsplit_once('.').map_or(file_name(&p), |(s, _)| s.to_string()));
                let name = caption.clone().map(|c| shorten(&c, 40)).or(label.clone()).or(image.clone());
                let key = label.or(caption).or(image).unwrap_or_else(|| format!("#{}", out.len()));
                out.push(Float { kind, key, name, content: collapse(&inner) });
                i += len.max(1);
            }
            None => i += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    out
}

/// Joins words back into text: no space before punctuation.
fn tidy(s: &str) -> String {
    let mut out = String::new();
    for w in s.split(' ') {
        if !out.is_empty() && !is_punct(w) {
            out.push(' ');
        }
        out.push_str(w);
    }
    out.trim_end_matches(['.', ',', ';', ':']).to_string()
}

/// The (first) brace argument of `\cmd` in `text`, after optional `*` and `[…]`.
fn command_arg(text: &str, cmd: &str) -> Option<String> {
    let pat = format!("\\{cmd}");
    let mut from = 0;
    while let Some(p) = text[from..].find(&pat) {
        let mut i = from + p + pat.len();
        from = i;
        if text[i..].chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            continue;
        }
        let b = text.as_bytes();
        if i < b.len() && b[i] == b'*' {
            i += 1;
        }
        loop {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && b[i] == b'[' {
                i = matching(text, i)? + 1;
            } else {
                break;
            }
        }
        if i < b.len() && b[i] == b'{' {
            let e = matching(text, i)?;
            return Some(text[i + 1..e].to_string());
        }
    }
    None
}

/// The string literal right after `call` (e.g. `image("plot.png"`).
fn string_arg(text: &str, call: &str) -> Option<String> {
    let r = &text[text.find(call)? + call.len()..];
    let r = r.trim_start().strip_prefix('"')?;
    Some(r[..r.find('"')?].to_string())
}

/// Display math, whitespace collapsed.
fn math(text: &str, typst: bool) -> Vec<String> {
    let mut out = Vec::new();
    let t = strip_comments(text, typst);
    let mut i = 0;
    while i < t.len() {
        let rest = &t[i..];
        let escaped = i > 0 && t.as_bytes()[i - 1] == b'\\';
        let found = if escaped {
            None
        } else if typst {
            // `$ x $` with spaces inside is display math in Typst.
            match rest.strip_prefix('$') {
                Some(r) if r.starts_with(char::is_whitespace) => r.find('$').map(|e| (e + 2, r[..e].to_string())),
                Some(r) => r.find('$').map(|e| (e + 2, String::new())),
                None => None,
            }
        } else if let Some(name) = env_name(rest).filter(|n| MATH_ENVS.contains(&n.as_str())) {
            let end = format!("\\end{{{name}}}");
            rest.find(&end).map(|e| (e + end.len(), rest[8 + name.len()..e].to_string()))
        } else if rest.starts_with("\\[") {
            rest.find("\\]").map(|e| (e + 2, rest[2..e].to_string()))
        } else if let Some(r) = rest.strip_prefix("$$") {
            r.find("$$").map(|e| (e + 4, r[..e].to_string()))
        } else {
            None
        };
        match found {
            Some((len, body)) => {
                if !body.trim().is_empty() {
                    out.push(collapse(&body));
                }
                i += len;
            }
            None => i += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    out
}

/// How many items of `a` are not in `b`, counting repeats.
fn multiset_minus(a: &[String], b: &[String]) -> usize {
    let mut left: BTreeMap<&String, usize> = BTreeMap::new();
    for x in b {
        *left.entry(x).or_default() += 1;
    }
    a.iter()
        .filter(|x| match left.get_mut(x) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .count()
}

/// Cited keys. In Typst, `@key` is a citation unless the document has a `<key>` label.
fn citations(text: &str, typst: bool, labels: &BTreeSet<String>) -> BTreeSet<String> {
    let t = strip_comments(text, typst);
    let mut out = BTreeSet::new();
    if typst {
        let ch: Vec<char> = t.chars().collect();
        for (i, &c) in ch.iter().enumerate() {
            if c == '@' && (i == 0 || !ch[i - 1].is_alphanumeric()) {
                let key: String = ch[i + 1..].iter().take_while(|&&c| is_label_char(c)).collect();
                let key = key.trim_end_matches(['.', ':']).to_string();
                if !key.is_empty() && !labels.contains(&key) {
                    out.insert(key);
                }
            }
        }
        let mut from = 0;
        while let Some(p) = t[from..].find("#cite(<") {
            let s = from + p + 7;
            if let Some(e) = t[s..].find('>') {
                out.insert(t[s..s + e].to_string());
            }
            from = s;
        }
        return out;
    }
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' {
            i += 1;
            continue;
        }
        let s = i + 1;
        let mut j = s;
        while j < b.len() && b[j].is_ascii_alphabetic() {
            j += 1;
        }
        let name = &t[s..j];
        i = j.max(s + 1);
        if !name.to_ascii_lowercase().contains("cite") {
            continue;
        }
        if j < b.len() && b[j] == b'*' {
            j += 1;
        }
        loop {
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < b.len() && b[j] == b'[' {
                match matching(&t, j) {
                    Some(e) => j = e + 1,
                    None => break,
                }
            } else {
                break;
            }
        }
        if j < b.len() && b[j] == b'{' {
            if let Some(e) = matching(&t, j) {
                out.extend(t[j + 1..e].split(',').map(str::trim).filter(|k| !k.is_empty()).map(String::from));
                i = e + 1;
            }
        }
    }
    out
}

/// Files pulled in with `\input`/`\include`/`\subfile` or Typst `#include`, by name without extension.
fn includes(text: &str, typst: bool) -> BTreeSet<String> {
    let t = strip_comments(text, typst);
    let stem = |p: &str| {
        let n = file_name(p.trim());
        n.rsplit_once('.').map_or(n.clone(), |(s, _)| s.to_string())
    };
    let mut out = BTreeSet::new();
    if typst {
        for l in t.lines() {
            if let Some(r) = l.trim_start().strip_prefix("#include") {
                if let Some(p) = r.trim_start().strip_prefix('"').and_then(|r| r.split('"').next()) {
                    out.insert(stem(p));
                }
            }
        }
        return out;
    }
    for cmd in ["input", "include", "subfile"] {
        let pat = format!("\\{cmd}");
        let mut from = 0;
        while let Some(p) = t[from..].find(&pat) {
            let at = from + p;
            from = at + pat.len();
            if let Some(arg) = command_arg(&t[at..], cmd) {
                out.insert(stem(&arg));
            }
        }
    }
    out
}

fn typst_labels(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut from = 0;
    while let Some(p) = text[from..].find('<') {
        let s = from + p + 1;
        let key: String = text[s..].chars().take_while(|&c| is_label_char(c)).collect();
        if !key.is_empty() && text[s + key.len()..].starts_with('>') {
            out.insert(key);
        }
        from = s;
    }
    out
}

// ---------- Preamble and bibliography ----------

fn packages(preamble: &str) -> BTreeSet<String> {
    let t = strip_comments(preamble, false);
    let mut out = BTreeSet::new();
    for cmd in ["usepackage", "RequirePackage"] {
        let mut from = 0;
        while let Some(p) = t[from..].find(&format!("\\{cmd}")) {
            let at = from + p;
            from = at + cmd.len() + 1;
            if let Some(arg) = command_arg(&t[at..], cmd) {
                out.extend(arg.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from));
            }
        }
    }
    out
}

/// Package → its options, from `\usepackage[opts]{a,b}`.
fn package_options(preamble: &str) -> BTreeMap<String, String> {
    let t = strip_comments(preamble, false);
    let mut out = BTreeMap::new();
    let mut from = 0;
    while let Some(p) = t[from..].find("\\usepackage") {
        let at = from + p + "\\usepackage".len();
        from = at;
        let rest = t[at..].trim_start();
        let start = t.len() - rest.len();
        let (opts, after) = if rest.starts_with('[') {
            match matching(&t, start) {
                Some(e) => (squeeze(&t[start + 1..e]), e + 1),
                None => continue,
            }
        } else {
            (String::new(), start)
        };
        let rest = t[after..].trim_start();
        if rest.starts_with('{') {
            let open = t.len() - rest.len();
            if let Some(e) = matching(&t, open) {
                for n in t[open + 1..e].split(',').map(str::trim).filter(|n| !n.is_empty()) {
                    out.insert(n.to_string(), opts.clone());
                }
            }
        }
    }
    out
}

/// The preamble without its `\usepackage` lines.
fn without_packages(preamble: &str) -> String {
    preamble
        .lines()
        .filter(|l| !l.trim_start().starts_with("\\usepackage") && !l.trim_start().starts_with("\\RequirePackage"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn bibliography(path: &str, old: &str, new: &str, out: &mut Vec<Fact>) {
    let (a, b) = (bib_entries(old), bib_entries(new));
    let reference = |k: &String, title: &Option<String>| Reference { key: k.clone(), title: title.clone() };
    let added: Vec<Reference> = b.iter().filter(|(k, _)| !a.contains_key(*k)).map(|(k, (t, _))| reference(k, t)).collect();
    let removed: Vec<Reference> = a.iter().filter(|(k, _)| !b.contains_key(*k)).map(|(k, (t, _))| reference(k, t)).collect();
    let updated: Vec<Reference> =
        b.iter().filter(|(k, (_, body))| a.get(*k).is_some_and(|(_, o)| o != body)).map(|(k, (t, _))| reference(k, t)).collect();
    for (change, entries) in [(Change::Added, added), (Change::Updated, updated), (Change::Removed, removed)] {
        if !entries.is_empty() {
            out.push(Fact { file: path.to_string(), section: None, what: What::References { change, entries } });
        }
    }
}

/// Entries of a `.bib` file: key → (title, whole entry with whitespace collapsed).
fn bib_entries(text: &str) -> BTreeMap<String, (Option<String>, String)> {
    let mut out = BTreeMap::new();
    let mut from = 0;
    while let Some(p) = text[from..].find('@') {
        let at = from + p;
        from = at + 1;
        let kind: String = text[at + 1..].chars().take_while(char::is_ascii_alphabetic).collect();
        if kind.is_empty() || matches!(kind.to_ascii_lowercase().as_str(), "comment" | "string" | "preamble") {
            continue;
        }
        let open = at + 1 + kind.len() + (text[at + 1 + kind.len()..].len() - text[at + 1 + kind.len()..].trim_start().len());
        if !text[open..].starts_with(['{', '(']) {
            continue;
        }
        let Some(close) = matching(text, open) else { continue };
        let inner = &text[open + 1..close];
        let Some((key, fields)) = inner.split_once(',') else { continue };
        let title = bib_field(fields, "title").map(|t| shorten(&collapse(&t.replace(['{', '}'], "")), 60));
        out.insert(key.trim().to_string(), (title, collapse(inner)));
        from = close + 1;
    }
    out
}

fn bib_field(fields: &str, name: &str) -> Option<String> {
    let low = fields.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = low[from..].find(name) {
        let at = from + p;
        from = at + name.len();
        if at > 0 && low.as_bytes()[at - 1].is_ascii_alphabetic() {
            continue; // booktitle
        }
        let rest = fields[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        let start = fields.len() - rest.len();
        return if rest.starts_with('{') {
            matching(fields, start).map(|e| fields[start + 1..e].to_string())
        } else if let Some(r) = rest.strip_prefix('"') {
            r.find('"').map(|e| r[..e].to_string())
        } else {
            None
        };
    }
    None
}

// ---------- Text helpers ----------

fn strip_comments(text: &str, typst: bool) -> String {
    text.lines()
        .map(|l| {
            if typst {
                match l.find("//") {
                    Some(p) if p == 0 || l.as_bytes()[p - 1] != b':' => &l[..p],
                    _ => l,
                }
            } else {
                let b = l.as_bytes();
                match (0..b.len()).find(|&i| b[i] == b'%' && (i == 0 || b[i - 1] != b'\\')) {
                    Some(p) => &l[..p],
                    None => l,
                }
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// [`collapse`], and no spaces around `,` and `=`: `[12pt, draft]` is `[12pt,draft]`.
fn squeeze(s: &str) -> String {
    let mut out = collapse(s);
    for (a, b) in [(" ,", ","), (", ", ","), (" =", "="), ("= ", "=")] {
        out = out.replace(a, b);
    }
    out
}

fn file_name(p: &str) -> String {
    p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()
}

/// Section title from a heading line: `\section{…}` (and chapter, part,
/// subsection) in LaTeX, `= …` in Typst.
pub(crate) fn heading(line: &str, typst: bool) -> Option<String> {
    let t = line.trim_start();
    if typst {
        let rest = t.strip_prefix('=')?.trim_start_matches('=');
        let title = rest.trim();
        let title = title.split(" <").next().unwrap_or(title).trim();
        return (!title.is_empty() && rest.starts_with(' ')).then(|| shorten(title, 40));
    }
    for cmd in ["\\chapter", "\\section", "\\subsection", "\\part"] {
        if let Some(rest) = t.strip_prefix(cmd) {
            let rest = rest.strip_prefix('*').unwrap_or(rest);
            // Skip an optional short title: \section[short]{long}
            let rest = if rest.starts_with('[') { rest.split_once(']').map(|(_, r)| r).unwrap_or(rest) } else { rest };
            let body = rest.strip_prefix('{')?;
            let mut depth = 1;
            let mut end = body.len();
            for (i, ch) in body.char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let title = clean_title(&body[..end]);
            return (!title.is_empty()).then(|| shorten(&title, 40));
        }
    }
    None
}

/// A LaTeX heading as plain text: `\\texorpdfstring{…}{plain}` → plain,
/// `\\textbf{x}` → x, `$F$` → F.
fn clean_title(raw: &str) -> String {
    let mut t = raw.to_string();
    while let Some(p) = t.find("\\texorpdfstring") {
        let rest = &t[p..];
        let first = rest.find('{').and_then(|o| matching(rest, o).map(|e| (o, e)));
        let second = first.and_then(|(_, e)| {
            let o = e + 1 + rest[e + 1..].find('{')?;
            rest[e + 1..o].trim().is_empty().then_some(())?;
            matching(rest, o).map(|e2| (o, e2))
        });
        match second {
            Some((o, e)) => t = format!("{}{}{}", &t[..p], &rest[o + 1..e], &rest[e + 1..]),
            None => break,
        }
    }
    let mut out = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let mut name = String::new();
                while let Some(&n) = chars.peek().filter(|n| n.is_ascii_alphabetic()) {
                    name.push(n);
                    chars.next();
                }
                if name.is_empty() {
                    if let Some(n) = chars.next() {
                        out.push(if n == '\\' { ' ' } else { n }); // \& → &
                    }
                }
            }
            '{' | '}' | '$' => {}
            '~' => out.push(' '),
            _ => out.push(c),
        }
    }
    collapse(&out)
}

/// "a", "a and b", "a, b and 3 more".
pub(crate) fn list(items: &[String], max: usize, noun: &str) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        n if n <= max => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
        n if max == 0 => format!("{n} {noun}"),
        n => format!("{} and {} more", items[..max].join(", "), n - max),
    }
}

pub(crate) fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max - 1).collect();
    // Prefer cutting at a word boundary.
    let cut = match cut.rfind([' ', ',']) {
        Some(i) if i > max / 2 => cut[..i].trim_end_matches([',', ' ']).to_string(),
        _ => cut,
    };
    format!("{cut}…")
}

// ---------- Message ----------

/// A one-line commit message from the facts, most important first, e.g.
/// "Add section “Results”, revise “Methods”, cite smith2021".
pub fn message(facts: &[Fact]) -> String {
    let mut msg = String::new();
    for part in parts(facts) {
        // A part may name a shorter form after ALT; "update preamble
        // (geometry options)" may fit as "update preamble".
        let mut forms: Vec<String> = part.split(ALT).map(str::to_string).collect();
        if let Some(short) = forms[0].split_once(" (").map(|(s, _)| s.to_string()) {
            forms.insert(1, short);
        }
        for p in forms {
            let candidate = if msg.is_empty() { p } else { format!("{msg}, {p}") };
            if msg.is_empty() || candidate.chars().count() <= MAX_SUBJECT {
                msg = candidate;
                break;
            }
        }
    }
    if let Some(first) = msg.chars().next() {
        msg = first.to_uppercase().collect::<String>() + &msg[first.len_utf8()..];
    }
    shorten(&msg, MAX_SUBJECT)
}

/// Separates a message part from a shorter form of it.
const ALT: char = '\u{1f}';

fn quoted(s: &str) -> String {
    format!("“{s}”")
}

/// Where a fact is, as the message names it: the section, else the file.
fn place(f: &Fact) -> String {
    f.section.as_deref().map_or_else(|| file_name(&f.file), quoted)
}

fn unique(items: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for i in items {
        if !out.contains(&i) {
            out.push(i);
        }
    }
    out
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        one.to_string()
    } else {
        many.to_string()
    }
}

/// Message parts in order of importance.
fn parts(facts: &[Fact]) -> Vec<String> {
    let mut out = Vec::new();
    let places = |pred: &dyn Fn(&What) -> bool| unique(facts.iter().filter(|f| pred(&f.what)).map(place));

    // Sections. One that left one file and appeared in another has moved.
    let removed = places(&|w| matches!(w, What::SectionRemoved));
    let moved: Vec<String> = places(&|w| matches!(w, What::SectionAdded)).into_iter().filter(|t| removed.contains(t)).collect();
    let added: Vec<String> = places(&|w| matches!(w, What::SectionAdded)).into_iter().filter(|t| !moved.contains(t)).collect();
    let removed: Vec<String> = removed.into_iter().filter(|t| !moved.contains(t)).collect();
    if !moved.is_empty() {
        out.push(format!("move {} {}", plural(moved.len(), "section", "sections"), list(&moved, 2, "sections")));
    }
    if !added.is_empty() {
        out.push(format!("add {} {}", plural(added.len(), "section", "sections"), list(&added, 2, "sections")));
    }
    let renames: Vec<&Fact> = facts.iter().filter(|f| matches!(f.what, What::SectionRenamed { .. })).collect();
    match renames.as_slice() {
        [] => {}
        [f] => {
            if let What::SectionRenamed { from } = &f.what {
                out.push(format!("rename {} to {}", quoted(from), place(f)));
            }
        }
        many => out.push(format!("rename {} sections", many.len())),
    }
    if !removed.is_empty() {
        out.push(format!("remove {} {}", plural(removed.len(), "section", "sections"), list(&removed, 2, "sections")));
    }
    let at = places(&|w| matches!(w, What::HeadingFormat));
    if !at.is_empty() {
        out.push(format!("update {} {}", plural(at.len(), "heading", "headings"), list(&at, 2, "headings")));
    }
    // A new chapter file says more than the edits around it.
    let new_docs = unique(
        facts
            .iter()
            .filter(|f| matches!(f.what, What::File { change: Change::Added, class: FileClass::Document }))
            .map(|f| file_name(&f.file)),
    );
    if !new_docs.is_empty() {
        out.push(format!("add {}", list(&new_docs, 2, "files")));
    }

    // Figures and tables.
    for (change, verb) in [(Change::Added, "add"), (Change::Updated, "update"), (Change::Removed, "remove")] {
        for (kind, noun) in [(FloatKind::Figure, "figure"), (FloatKind::Table, "table")] {
            let names: Vec<&Option<String>> = facts
                .iter()
                .filter_map(|f| match &f.what {
                    What::Float { float, change: c, name } if *float == kind && *c == change => Some(name),
                    _ => None,
                })
                .collect();
            match names.as_slice() {
                [] => {}
                [Some(n)] => out.push(format!("{verb} {noun} {}", quoted(n))),
                [None] => out.push(format!("{verb} a {noun}")),
                many => out.push(format!("{verb} {} {noun}s", many.len())),
            }
        }
    }

    // Running text.
    // One small change says itself: "change “BANK1” to “BANK2” in “MBC1”".
    // So does the same small change in several places: "change “Kilic” to “Kılıç” in 3 sections".
    let prose: Vec<&Fact> = facts.iter().filter(|f| matches!(f.what, What::Prose { .. })).collect();
    let mut prose_done = false;
    let single = |f: &Fact| match &f.what {
        What::Prose { verb: Verb::Edit, added, removed, examples } if examples.len() == 1 && added + removed <= 6 => {
            Some(examples[0].clone())
        }
        _ => None,
    };
    if let Some(e) = prose.first().and_then(|f| single(f)) {
        if prose.iter().all(|f| single(f).as_ref() == Some(&e)) {
            prose_done = true;
            let at = unique(prose.iter().map(|f| place(f)));
            let at = if at.len() > 2 { format!("{} sections", at.len()) } else { list(&at, 2, "sections") };
            out.push(match (e.split_once(" → "), e.strip_prefix('+'), e.strip_prefix('−')) {
                (Some((a, b)), ..) => format!("change {a} to {b} in {at}"),
                (_, Some(a), _) => format!("add {a} to {at}"),
                (_, _, Some(r)) => format!("remove {r} from {at}"),
                _ => format!("edit {at}"),
            });
        }
    }
    for (v, word) in [(Verb::Revise, "revise"), (Verb::Extend, "extend"), (Verb::Shorten, "shorten"), (Verb::Edit, "edit")] {
        if prose_done {
            break;
        }
        let at = places(&|w| matches!(w, What::Prose { verb, .. } if *verb == v));
        if !at.is_empty() {
            out.push(format!("{word} {}", list(&at, 2, "sections")));
        }
    }
    let at = places(&|w| matches!(w, What::Math { .. }));
    let prose_at = places(&|w| matches!(w, What::Prose { .. }));
    if !at.is_empty() {
        let math: Vec<(Change, usize)> = facts
            .iter()
            .filter_map(|f| match f.what {
                What::Math { change, count } => Some((change, count)),
                _ => None,
            })
            .collect();
        let total: usize = math.iter().map(|m| m.1).sum();
        let all = |c: Change| math.iter().all(|m| m.0 == c);
        let what = if all(Change::Added) {
            format!("add {total} {}", plural(total, "equation", "equations"))
        } else if all(Change::Removed) {
            format!("remove {total} {}", plural(total, "equation", "equations"))
        } else {
            "update equations".to_string()
        };
        // The sections are named already by the text part.
        out.push(if at.iter().all(|a| prose_at.contains(a)) { what } else { format!("{what} in {}", list(&at, 2, "sections")) });
    }

    // Citations and references. A key dropped in one place and cited in another has moved.
    let cited = |change: Change| {
        unique(facts.iter().flat_map(|f| match &f.what {
            What::Citations { change: c, keys } if *c == change => keys.clone(),
            _ => Vec::new(),
        }))
    };
    let moved: Vec<String> = cited(Change::Added).into_iter().filter(|k| cited(Change::Removed).contains(k)).collect();
    if !moved.is_empty() {
        out.push(if moved.len() <= 2 {
            format!("move {} {}", plural(moved.len(), "citation of", "citations of"), list(&moved, 2, ""))
        } else {
            format!("move {} citations", moved.len())
        });
    }
    for (change, one, many) in [(Change::Added, "cite", "add {} citations"), (Change::Removed, "drop citation of", "drop {} citations")] {
        let keys: Vec<String> = cited(change).into_iter().filter(|k| !moved.contains(k)).collect();
        if !keys.is_empty() {
            out.push(if keys.len() <= 2 { format!("{one} {}", list(&keys, 2, "")) } else { many.replace("{}", &keys.len().to_string()) });
        }
    }
    for (change, verb) in [(Change::Added, "add"), (Change::Updated, "update"), (Change::Removed, "remove")] {
        let keys = unique(facts.iter().flat_map(|f| match &f.what {
            What::References { change: c, entries } if *c == change => entries.iter().map(|e| e.key.clone()).collect(),
            _ => Vec::new(),
        }));
        if !keys.is_empty() {
            out.push(if keys.len() <= 2 {
                format!("{verb} {} {}", plural(keys.len(), "reference", "references"), list(&keys, 2, ""))
            } else {
                format!("{verb} {} references", keys.len())
            });
        }
    }

    for (change, verb) in [(Change::Updated, "update"), (Change::Added, "load"), (Change::Removed, "drop")] {
        let names = unique(facts.iter().flat_map(|f| match &f.what {
            What::Packages { change: c, names } if *c == change => names.clone(),
            _ => Vec::new(),
        }));
        match names.as_slice() {
            [] => {}
            // "cetz 0.4.0" → "update cetz to 0.4.0"
            [one] if change == Change::Updated => out.push(match one.split_once(' ') {
                Some((n, v)) => format!("update {n} to {v}"),
                None => format!("update {one}"),
            }),
            _ if change == Change::Updated => {
                let bare: Vec<String> = names.iter().map(|n| n.split(' ').next().unwrap_or(n).to_string()).collect();
                out.push(format!("update {}", list(&bare, 2, "packages")));
            }
            _ => out.push(format!("{verb} {}", list(&names, 2, "packages"))),
        }
    }
    // Whole files.
    for (change, verb) in [(Change::Added, "add"), (Change::Updated, "update"), (Change::Removed, "remove")] {
        let names: Vec<String> =
            unique(facts.iter().filter(|f| matches!(f.what, What::File { change: c, .. } if c == change)).map(|f| file_name(&f.file)))
                .into_iter()
                .filter(|n| !new_docs.contains(n))
                .collect();
        if !names.is_empty() {
            out.push(format!("{verb} {}", list(&names, 2, "files")));
        }
    }
    let renames: Vec<&Fact> = facts.iter().filter(|f| matches!(f.what, What::FileRenamed { .. })).collect();
    match renames.as_slice() {
        [] => {}
        [f] => {
            if let What::FileRenamed { from } = &f.what {
                let (a, b) = (file_name(from), file_name(&f.file));
                out.push(if a == b {
                    let dir = f.file.rsplit_once('/').map_or(String::from("the project folder"), |(d, _)| format!("{d}/"));
                    format!("move {a} to {dir}")
                } else {
                    format!("rename {a} to {b}")
                });
            }
        }
        many => out.push(format!("rename {} files", many.len())),
    }
    // A new file that is also newly included is already named above.
    let added_files: Vec<String> = facts
        .iter()
        .filter(|f| matches!(f.what, What::File { change: Change::Added, .. }))
        .map(|f| file_name(&f.file).rsplit_once('.').map_or(file_name(&f.file), |(s, _)| s.to_string()))
        .collect();
    for (change, verb) in [(Change::Added, "include"), (Change::Removed, "stop including")] {
        let files = unique(facts.iter().flat_map(|f| match &f.what {
            What::Includes { change: c, files } if *c == change => files.clone(),
            _ => Vec::new(),
        }));
        let files: Vec<String> = files.into_iter().filter(|f| change == Change::Removed || !added_files.contains(f)).collect();
        if !files.is_empty() {
            out.push(format!("{verb} {}", list(&files, 2, "files")));
        }
    }

    // Small things.
    let at = places(&|w| matches!(w, What::Typos { .. }));
    let typos: Vec<&Fact> = facts.iter().filter(|f| matches!(f.what, What::Typos { .. })).collect();
    if let [Fact { what: What::Typos { count: 1, examples }, .. }] = typos.as_slice() {
        match examples.first().and_then(|e| e.split_once(" → ")) {
            Some((a, b)) if a.chars().count() > 3 => out.push(format!("fix typo {a} → {b} in {}", at[0])),
            _ => out.push(format!("fix a typo in {}", at[0])),
        }
    } else if !at.is_empty() {
        out.push(format!("fix typos in {}", list(&at, 2, "sections")));
    }
    let mut commands: Vec<String> = Vec::new();
    let mut kinds: Vec<&str> = Vec::new();
    for f in facts {
        if let What::Preamble { commands: c, .. } = &f.what {
            let kind = if is_typst(&f.file) { "document settings" } else { "preamble" };
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
            commands.extend(c.iter().filter(|n| !commands.contains(n)).cloned().collect::<Vec<_>>());
        }
    }
    let pre: Vec<&Fact> = facts.iter().filter(|f| matches!(f.what, What::Preamble { .. })).collect();
    if let [f] = pre.as_slice() {
        if let What::Preamble { commands, lines } = &f.what {
            if let Some(p) = setting_excerpt(commands, lines, is_typst(&f.file)) {
                out.push(format!("{p}{ALT}update {}", kinds[0]));
                kinds.clear();
            }
        }
    }
    for kind in kinds {
        out.push(match commands.len() {
            0 => format!("update {kind}"),
            _ => format!("update {kind} ({})", list(&commands, 2, "settings")),
        });
    }
    let at = places(&|w| matches!(w, What::Markup));
    if !at.is_empty() {
        out.push(format!("update formatting in {}", list(&at, 2, "sections")));
    }
    let at = places(&|w| matches!(w, What::Reformat));
    if !at.is_empty() {
        out.push(format!("reformat {}", list(&at, 2, "sections")));
    }
    let at = places(&|w| matches!(w, What::Comments));
    if !at.is_empty() {
        out.push(format!("update comments in {}", list(&at, 2, "sections")));
    }
    out
}

/// One changed setting line as a message part: "add “\pgfplotsset{compat=1.16}” to preamble",
/// "add “head=0cm” to geometry", "change “12pt” to “11pt” in documentclass".
fn setting_excerpt(commands: &[String], lines: &[String], typst: bool) -> Option<String> {
    let [line] = lines else { return None };
    let unquote = |s: &str| s.trim().trim_start_matches('“').trim_end_matches('”').trim_end_matches(',').trim().to_string();
    let kind = if typst { "document settings" } else { "preamble" };
    let target = match commands {
        [] => kind.to_string(),
        [c] if !c.ends_with(" options") => c.clone(),
        [c] => c.trim_end_matches(" options").to_string(),
        _ => return None,
    };
    let short = |s: &str| {
        let s = s.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(s);
        (!s.is_empty() && s.chars().count() <= 40).then(|| quoted(s))
    };
    if let Some((a, b)) = line.split_once(" → ") {
        let (a, b) = (unquote(a), unquote(b));
        // Only the part that differs: “\documentclass[12pt]{report}” → “12pt”.
        let split = |s: &str| -> Vec<String> { s.split_inclusive(['[', ']', '{', '}', ',', '(', ')', ' ']).map(str::to_string).collect() };
        let (ta, tb) = (split(&a), split(&b));
        let g = gaps(&ta, &tb);
        let [(ra, rb)] = g.as_slice() else { return None };
        let part = |t: &[String]| t.concat().trim_end_matches(['[', ']', '{', '}', ',', '(', ')', ' ']).trim().to_string();
        let (x, y) = (part(&ta[ra.clone()]), part(&tb[rb.clone()]));
        return match (x.is_empty(), y.is_empty()) {
            (true, false) => Some(format!("add {} to {target}", short(&y)?)),
            (false, true) => Some(format!("remove {} from {target}", short(&x)?)),
            (false, false) => Some(format!("change {} to {} in {target}", short(&x)?, short(&y)?)),
            _ => None,
        };
    }
    // A whole command line belongs to the preamble, a line inside one to that command.
    let whole = |l: &str| if l.starts_with(['\\', '#']) { kind.to_string() } else { target.clone() };
    if let Some(a) = line.strip_prefix('+').map(unquote) {
        return Some(format!("add {} to {}", short(&a)?, whole(&a)));
    }
    let r = line.strip_prefix('−').map(unquote)?;
    Some(format!("remove {} from {}", short(&r)?, whole(&r)))
}

// ---------- Display (tests, and later the model's input) ----------

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Change::Added => "added",
            Change::Removed => "removed",
            Change::Updated => "updated",
        })
    }
}

impl fmt::Display for Fact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        if let Some(s) = &self.section {
            write!(f, " › {}", quoted(s))?;
        }
        f.write_str(": ")?;
        let names = |v: &[String]| v.join(", ");
        match &self.what {
            What::SectionAdded => write!(f, "section added"),
            What::SectionRemoved => write!(f, "section removed"),
            What::SectionRenamed { from } => write!(f, "section renamed from {}", quoted(from)),
            What::Prose { verb, added, removed, examples } => {
                let verb = match verb {
                    Verb::Revise => "revised",
                    Verb::Extend => "extended",
                    Verb::Shorten => "shortened",
                    Verb::Edit => "edited",
                };
                write!(f, "text {verb} ({added} words added, {removed} removed)")?;
                if !examples.is_empty() {
                    write!(f, ": {}", examples.join("; "))?;
                }
                Ok(())
            }
            What::Typos { count, examples } => write!(f, "typos fixed ({count}): {}", examples.join("; ")),
            What::Reformat => write!(f, "reformatted"),
            What::Markup => write!(f, "same words, other markup or math"),
            What::HeadingFormat => write!(f, "heading markup changed"),
            What::Comments => write!(f, "comments changed"),
            What::Float { float, change, name } => {
                write!(f, "{} {change}", format!("{float:?}").to_lowercase())?;
                match name {
                    Some(n) => write!(f, " {}", quoted(n)),
                    None => Ok(()),
                }
            }
            What::Math { change, count } => write!(f, "equations {change} ({count})"),
            What::Citations { change, keys } => write!(f, "citations {change}: {}", names(keys)),
            What::Packages { change, names: n } => write!(f, "packages {change}: {}", names(n)),
            What::Preamble { commands, lines } => {
                f.write_str(if self.file.ends_with(".typ") { "settings changed" } else { "preamble changed" })?;
                if !commands.is_empty() {
                    write!(f, " ({})", commands.join(", "))?;
                }
                if !lines.is_empty() {
                    write!(f, ": {}", lines.join("; "))?;
                }
                Ok(())
            }
            What::References { change, entries } => {
                let list: Vec<String> = entries
                    .iter()
                    .map(|e| match &e.title {
                        Some(t) => format!("{} {}", e.key, quoted(t)),
                        None => e.key.clone(),
                    })
                    .collect();
                write!(f, "references {change}: {}", list.join(", "))
            }
            What::Includes { change, files } => write!(f, "includes {change}: {}", names(files)),
            What::File { change, class } => write!(f, "{} {change}", format!("{class:?}").to_lowercase()),
            What::FileRenamed { from } => write!(f, "renamed from {from}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn modified(path: &str, old: &str, new: &str) -> FileChange {
        FileChange { path: path.into(), old_path: None, kind: ChangeKind::Modified, old: Some(old.into()), new: Some(new.into()) }
    }

    fn doc(body: &str) -> String {
        format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n")
    }

    fn msg(files: &[FileChange]) -> String {
        message(&analyse(files))
    }

    #[test]
    fn finds_headings() {
        assert_eq!(heading("\\section{Introduction}", false).as_deref(), Some("Introduction"));
        assert_eq!(heading("  \\subsection*[Short]{A {\\em long} title}", false).as_deref(), Some("A long title"));
        assert_eq!(heading("== Results", true).as_deref(), Some("Results"));
        assert_eq!(heading("== Results <sec:results>", true).as_deref(), Some("Results"));
        assert_eq!(heading("=not a heading", true), None);
        assert_eq!(heading("text \\section{x}", false), None);
        assert_eq!(heading("\\section{\\textbf{Education}}", false).as_deref(), Some("Education"));
        assert_eq!(heading("\\section{$F$-Algebras}", false).as_deref(), Some("F-Algebras"));
        assert_eq!(heading("\\chapter{PA\\texorpdfstring{$^2$}{\\^{}2}: Privacy}", false).as_deref(), Some("PA^2: Privacy"));
        assert_eq!(heading("\\section{Q\\&A~session}", false).as_deref(), Some("Q&A session"));
    }

    #[test]
    fn numbers_and_versions_are_facts() {
        assert!(!close("BANK1", "BANK2"));
        let old = "#import \"@preview/cetz:0.3.1\": canvas\n#set text(lang: \"en\")\n= A\nText.\n";
        let new = "#import \"@preview/cetz:0.4.0\": canvas\n#import \"@preview/fletcher:0.5.1\"\n#set text(lang: \"en\")\n= A\nText.\n";
        assert_eq!(msg(&[modified("main.typ", old, new)]), "Update cetz to 0.4.0, load fletcher");
    }

    #[test]
    fn preamble_files_and_moved_sections() {
        let old = "\\usepackage{a}\n\\newcommand{\\x}{\\chapter*{Abstract}}\n";
        let new = "\\usepackage{a,b}\n\\newcommand{\\x}{\\chapter*{Abstract}}\n";
        assert_eq!(msg(&[modified("preamble.tex", old, new)]), "Load b");
        let a = modified("main.tex", &doc("\\section{Thanks}\nTo all.\n\\section{Intro}\nHi.\n"), &doc("\\section{Intro}\nHi.\n"));
        let b = modified("back.tex", "\\section{End}\nBye.\n", "\\section{End}\nBye.\n\\section{Thanks}\nTo all.\n");
        assert_eq!(msg(&[a, b]), "Move section “Thanks”");
    }

    #[test]
    fn findings_from_real_commits() {
        // A package line doesn't belong to the multi-line command above it.
        let old = "\\documentclass{article}\n\\hypersetup{\n  colorlinks\n}\n\\begin{document}\nHi.\n\\end{document}\n";
        let new =
            "\\documentclass{article}\n\\hypersetup{\n  colorlinks\n}\n\\usepackage{mathptmx}\n\\begin{document}\nHi.\n\\end{document}\n";
        assert_eq!(msg(&[modified("a.tex", old, new)]), "Load mathptmx");
        // Words moved into math are formatting, not removed text.
        let m = msg(&[modified(
            "a.tex",
            &doc("\\section{Cat}\nLet F be a functor on \\textbf{FinSet}.\n"),
            &doc("\\section{Cat}\nLet $F$ be a functor on $\\cat{FinSet}$.\n"),
        )]);
        assert_eq!(m, "Update formatting in “Cat”");
        // The same replacement in several places.
        let a = modified("a.tex", &doc("\\section{A}\nThe BOOT ROM starts.\n"), &doc("\\section{A}\nThe BANK ROM starts.\n"));
        let b = modified("b.tex", &doc("\\section{B}\nRead the BOOT flag.\n"), &doc("\\section{B}\nRead the BANK flag.\n"));
        assert_eq!(msg(&[a, b]), "Change “BOOT” to “BANK” in “A” and “B”");
        // A citation that moved between sections.
        let old = doc("\\section{A}\nOne \\cite{k1}.\n\\section{B}\nTwo.\n");
        let new = doc("\\section{A}\nOne.\n\\section{B}\nTwo \\cite{k1}.\n");
        assert_eq!(msg(&[modified("a.tex", &old, &new)]), "Move citation of k1");
        // One short preamble line says itself; spaces in options are no change.
        let pre = |p: &str| format!("\\documentclass[12pt, draft]{{report}}\n{p}\\begin{{document}}\nHi.\n\\end{{document}}\n");
        let m = msg(&[modified("a.tex", &pre(""), &pre("\\pgfplotsset{compat=1.16}\n"))]);
        assert_eq!(m, "Add “\\pgfplotsset{compat=1.16}” to preamble");
        let m = msg(&[modified("a.tex", &pre(""), &pre("").replace("12pt, draft", "11pt, draft"))]);
        assert_eq!(m, "Change “12pt” to “11pt” in documentclass");
        let a = modified("a.tex", &pre("\\usepackage[a, b]{x}\n"), &pre("\\usepackage[a,b]{x}\n").replace("12pt, draft", "12pt,draft"));
        assert_eq!(msg(&[a]), "Reformat a.tex");
        // Equations in a section the message names already.
        let m = msg(&[modified(
            "a.tex",
            &doc("\\section{M}\nWe show it.\n"),
            &doc("\\section{M}\nWe show it, and more so for large n.\n\\[ x = 1 \\]\n"),
        )]);
        assert_eq!(m, "Add “, and more so for large n” to “M”, add 1 equation");
        // Heading markup, and comments in a file of settings.
        let m = msg(&[modified("a.tex", &doc("\\section{Intro}\nHi.\n"), &doc("\\section{\\texorpdfstring{Intro}{Intro}}\nHi.\n"))]);
        assert_eq!(m, "Update heading “Intro”");
        assert_eq!(msg(&[modified("pre.tex", "\\usepackage{a}\n", "% fonts\n\\usepackage{a}\n")]), "Update comments in pre.tex");
        let m = msg(&[modified("a.typ", "= A\nHi.\n", "#import \"t.typ\"\n= A\nHi.\n")]);
        assert_eq!(m, "Add “#import \"t.typ\"” to document settings");
    }

    #[test]
    fn lists_and_shortens() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(list(&v(&["a"]), 2, "files"), "a");
        assert_eq!(list(&v(&["a", "b"]), 2, "files"), "a and b");
        assert_eq!(list(&v(&["a", "b", "c", "d"]), 2, "files"), "a, b and 2 more");
        let s = shorten(&"word ".repeat(30), 72);
        assert!(s.chars().count() <= 72 && s.ends_with('…'));
    }

    #[test]
    fn words_leave_out_commands_and_keys() {
        assert_eq!(words("A \\emph{nice} result~\\cite[p.~3]{smith2021}.", false), ["A", "nice", "result", "."]);
        assert_eq!(words("See \\href{https://x.org}{the site}, \\ref{fig:a}", false), ["See", "the", "site", ","]);
        assert_eq!(words("It's *bold* and #emph[this] @smith2021 <lbl>", true), ["It's", "bold", "and", "this"]);
        assert_eq!(words("#link(\"https://x.org\")[here]", true), ["here"]);
    }

    #[test]
    fn blank_keeps_lines_and_drops_floats() {
        let t = "a % note\n\\begin{figure}\nx\n\\end{figure}\nb $x^2$ c\n";
        assert_eq!(blank(t, false), "a \n\n\n\nb  c\n");
        let t = "#set text(lang: \"de\")\nHi // c\n#figure(\n  image(\"a.png\"),\n) <f>\nend $ x $\n";
        assert_eq!(blank(t, true), "\nHi \n\n\n\nend \n");
    }

    #[test]
    fn gaps_align_words() {
        let a = ["a", "b", "c", "d"];
        let b = ["a", "x", "c", "d", "e"];
        assert_eq!(gaps(&a, &b), vec![(1..2, 1..2), (4..4, 4..5)]);
        assert!(gaps(&a, &a).is_empty());
    }

    #[test]
    fn typos_are_small_corrections() {
        assert_eq!(distance("teh", "the"), 1);
        assert!(close("recieve", "receive"));
        assert!(close("Word", "word"));
        assert!(!close("is", "it"));
        assert!(!close("cat", "dog"));
    }

    #[test]
    fn verbs_follow_the_amount_of_text() {
        let old = doc("\\section{Intro}\nShort text here.\n");
        let longer = doc(&format!("\\section{{Intro}}\nShort text here. {}\n", "More words follow. ".repeat(10)));
        assert_eq!(msg(&[modified("main.tex", &old, &longer)]), "Extend “Intro”");
        assert_eq!(msg(&[modified("main.tex", &longer, &old)]), "Shorten “Intro”");
        let other = doc(&format!("\\section{{Intro}}\nShort text here. {}\n", "Different sentences now. ".repeat(10)));
        assert_eq!(msg(&[modified("main.tex", &longer, &other)]), "Revise “Intro”");
        let typo = doc("\\section{Intro}\nShort txet here.\n");
        assert_eq!(msg(&[modified("main.tex", &typo, &old)]), "Fix typo “txet” → “text” in “Intro”");
    }

    #[test]
    fn reflowed_text_is_not_an_edit() {
        let old = doc("\\section{Intro}\nOne two three\nfour five.\n");
        let new = doc("\\section{Intro}\nOne two\nthree four five.\n");
        assert_eq!(msg(&[modified("main.tex", &old, &new)]), "Reformat “Intro”");
    }

    #[test]
    fn file_level_changes() {
        let add = FileChange { path: "fig/plot.png".into(), old_path: None, kind: ChangeKind::Untracked, old: None, new: None };
        let del = FileChange { path: "old.png".into(), old_path: None, kind: ChangeKind::Deleted, old: None, new: None };
        let ren = FileChange {
            path: "chapters/intro.tex".into(),
            old_path: Some("intro.tex".into()),
            kind: ChangeKind::Renamed,
            old: Some("x".into()),
            new: Some("x".into()),
        };
        assert_eq!(msg(&[add, del, ren]), "Add plot.png, remove old.png, move intro.tex to chapters/");
    }

    #[test]
    fn long_messages_keep_the_important_parts() {
        let titles: Vec<String> = (1..=6).map(|i| format!("A rather long section title number {i}")).collect();
        let new = doc(&titles.iter().map(|t| format!("\\section{{{t}}}\nText.\n")).collect::<String>());
        let m = msg(&[modified("main.tex", &doc(""), &new)]);
        assert!(m.starts_with("Add sections “A rather long"), "{m}");
        assert!(m.chars().count() <= MAX_SUBJECT, "{m}");
    }

    /// Golden files: `testdata/changes/<case>/{old,new}/…` → `expected.txt`
    /// (the facts, `---`, the message). `UPDATE_GOLDEN=1` rewrites them.
    #[test]
    fn golden() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/core/testdata/changes");
        let update = std::env::var_os("UPDATE_GOLDEN").is_some();
        let mut cases: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        cases.sort();
        assert!(!cases.is_empty());
        let mut failed = Vec::new();
        for case in cases {
            let facts = analyse(&load_case(&case));
            let mut actual: String = facts.iter().map(|f| format!("{f}\n")).collect();
            actual.push_str(&format!("---\n{}\n", message(&facts)));
            let expected_path = case.join("expected.txt");
            if update {
                fs::write(&expected_path, &actual).unwrap();
                continue;
            }
            let expected = fs::read_to_string(&expected_path).unwrap_or_default().replace("\r\n", "\n");
            if expected != actual {
                failed.push(format!("{}:\n--- expected\n{expected}--- actual\n{actual}", case.display()));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    fn load_case(case: &Path) -> Vec<FileChange> {
        fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            let Ok(rd) = fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(base, &p, out);
                } else {
                    let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                    out.insert(rel, fs::read(&p).unwrap());
                }
            }
        }
        let (mut old, mut new) = (BTreeMap::new(), BTreeMap::new());
        walk(&case.join("old"), &case.join("old"), &mut old);
        walk(&case.join("new"), &case.join("new"), &mut new);
        let text =
            |path: &str, b: Option<&Vec<u8>>| b.filter(|_| wants_text(path)).map(|b| String::from_utf8_lossy(b).replace("\r\n", "\n"));
        let paths: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
        paths
            .into_iter()
            .filter_map(|p| {
                let kind = match (old.get(p), new.get(p)) {
                    (Some(a), Some(b)) if a == b => return None,
                    (Some(_), Some(_)) => ChangeKind::Modified,
                    (None, Some(_)) => ChangeKind::Untracked,
                    (Some(_), None) => ChangeKind::Deleted,
                    (None, None) => return None,
                };
                Some(FileChange { path: p.clone(), old_path: None, kind, old: text(p, old.get(p)), new: text(p, new.get(p)) })
            })
            .collect()
    }
}
