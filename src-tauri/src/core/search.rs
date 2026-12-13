//! Project-wide search and replace: every text file of the project, with the
//! editor's unsaved buffers taking the place of the files on disk.
//!
//! Files that `.gitignore` (or `.ignore`, `.git/info/exclude`) excludes are
//! skipped, as are binaries, files LaTeX generates (`.aux`, `.log` …), the
//! build folder and very large files. Text is searched with `\n` line breaks,
//! as the editor holds it; positions are 1-based lines and 1-based columns in
//! UTF-16 code units, which is what the editor counts in.

use super::edits::to_lf;
use super::error::{AppError, ErrorSource, Result};
use super::project::{self, SKIP_DIRS};
use regex::{NoExpand, Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

/// Files larger than this are not searched (a thesis chapter is well under 1 MB).
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// More matches than this are not listed (the search says so).
pub const MAX_MATCHES: usize = 5000;
/// Searching stops after this many files.
pub const MAX_FILES: usize = 50_000;
/// Longest preview of a line around a match, in characters.
const PREVIEW_CHARS: usize = 160;
/// Characters shown before the match when a long line is cut.
const PREVIEW_BEFORE: usize = 50;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    pub query: String,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub whole_word: bool,
    #[serde(default)]
    pub regex: bool,
}

/// A compiled query.
pub struct Matcher {
    re: Regex,
    /// Plain-text queries replace literally (`$1` stays `$1`).
    literal: bool,
}

impl Matcher {
    pub fn new(q: &SearchQuery) -> Result<Self> {
        if q.query.is_empty() {
            return Err(AppError::new(ErrorSource::App, "Nothing to search for").hint("Type the text you want to find."));
        }
        let pattern = if q.regex {
            if q.whole_word {
                format!(r"\b(?:{})\b", q.query)
            } else {
                q.query.clone()
            }
        } else {
            let escaped = regex::escape(&to_lf(&q.query));
            if q.whole_word {
                // `\b` only where the query starts or ends with a word character:
                // "whole word" for `\cite` means "not followed by more letters".
                let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
                let pre = if word(q.query.chars().next()) { r"\b" } else { "" };
                let post = if word(q.query.chars().last()) { r"\b" } else { "" };
                format!("{pre}{escaped}{post}")
            } else {
                escaped
            }
        };
        let re = RegexBuilder::new(&pattern)
            .case_insensitive(!q.case_sensitive)
            .multi_line(true)
            .size_limit(1 << 22)
            .build()
            .map_err(|e| regex_error(&q.query, e))?;
        Ok(Self { re, literal: !q.regex })
    }

    /// Byte ranges of the non-empty matches in `text`.
    fn find<'a>(&'a self, text: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
        self.re.find_iter(text).filter(|m| !m.is_empty()).map(|m| (m.start(), m.end()))
    }
}

fn regex_error(query: &str, e: regex::Error) -> AppError {
    match e {
        regex::Error::Syntax(msg) => {
            // The parser's message already points at the spot with ^^^; keep its last line short.
            AppError::new(ErrorSource::App, "The regular expression isn't valid")
                .detail(msg.trim().to_string())
                .hint(format!(
                    "Check brackets and escapes in “{query}”. To search for a character like ( [ . * + ? \\ literally, put a backslash before it, or switch off “Regular expression”."
                ))
        }
        regex::Error::CompiledTooBig(_) => AppError::new(ErrorSource::App, "The regular expression is too large")
            .hint("Simplify it, e.g. use fewer repetitions like {1000}."),
        other => AppError::new(ErrorSource::App, "The regular expression isn't valid").detail(other.to_string()),
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatch {
    /// 1-based line of the match's start.
    pub line: usize,
    /// 1-based column (UTF-16 code units) of the start.
    pub column: usize,
    /// Line and column just after the match (the end may be on a later line for a regex with `\n`).
    pub end_line: usize,
    pub end_column: usize,
    /// The line, cut around the match if it is long (`…` marks a cut).
    pub preview: String,
    /// The match inside `preview`, in UTF-16 code units (end exclusive).
    pub preview_from: usize,
    pub preview_to: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMatches {
    pub path: String,
    pub matches: Vec<SearchMatch>,
    /// Content tag of the file on disk as searched (for a later replace); null for unsaved buffers.
    pub tag: Option<String>,
    /// The editor's unsaved text was searched.
    pub buffer: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub files: Vec<FileMatches>,
    pub match_count: usize,
    pub files_searched: usize,
    /// Stopped at [`MAX_MATCHES`] or [`MAX_FILES`]: there may be more.
    pub truncated: bool,
    /// Text files left out because they are larger than [`MAX_FILE_BYTES`].
    pub skipped_large: Vec<String>,
}

/// A project file that may be searched.
struct Candidate {
    rel: String,
    len: u64,
}

/// The project's text-file candidates in path order: ignored, generated,
/// build-output and VCS folders already left out.
fn candidates(root: &Path) -> Vec<Candidate> {
    let mut out = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        // Dot files like .latexmkrc are searched; .git and friends are skipped below.
        .hidden(false)
        // A project that isn't a Git repository (yet) still has its .gitignore honoured.
        .require_git(false)
        .follow_links(false)
        .sort_by_file_name(|a, b| a.cmp(b))
        .filter_entry(|e| {
            let is_dir = e.file_type().is_some_and(|t| t.is_dir());
            !(is_dir && e.file_name().to_str().is_some_and(|n| SKIP_DIRS.contains(&n)))
        })
        .build();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if project::is_generated(&name) || is_known_binary(&name) {
            continue;
        }
        let Some(rel) = project::to_rel(root, entry.path()) else { continue };
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        out.push(Candidate { rel, len });
        if out.len() >= MAX_FILES {
            break;
        }
    }
    out
}

/// Extensions that are never text; saves reading them just to find a NUL byte.
fn is_known_binary(name: &str) -> bool {
    const EXT: &[&str] = &[
        "pdf", "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "ico", "eps", "ps", "zip", "gz", "tgz", "xz", "7z", "rar", "otf",
        "ttf", "woff", "woff2", "pfb", "mp3", "mp4", "mov", "wav", "docx", "xlsx", "pptx", "odt", "exe", "dll", "so", "dylib", "class",
        "o", "pyc",
    ];
    let lower = name.to_ascii_lowercase();
    lower.rsplit_once('.').is_some_and(|(_, ext)| EXT.contains(&ext))
}

/// Text of a file on disk with `\n` line breaks and its content tag; None for binaries and non-UTF-8 files.
fn read_disk_text(root: &Path, rel: &str) -> Option<(String, String)> {
    let abs = project::resolve(root, rel).ok()?;
    let bytes = fs::read(abs).ok()?;
    if project::binary_kind(&bytes).is_some() {
        return None;
    }
    let tag = project::content_tag(&bytes);
    let text = String::from_utf8(bytes).ok()?;
    Some((to_lf(&text), tag))
}

/// Searches the project. `buffers` maps project paths to the editor's unsaved text.
pub fn search(root: &Path, q: &SearchQuery, buffers: &HashMap<String, String>) -> Result<SearchResults> {
    let matcher = Matcher::new(q)?;
    let mut res = SearchResults::default();
    let files = candidates(root);
    if files.len() >= MAX_FILES {
        res.truncated = true;
    }
    for c in files {
        if res.match_count >= MAX_MATCHES {
            res.truncated = true;
            break;
        }
        let (text, tag, buffer) = match buffers.get(&c.rel) {
            Some(t) => (if t.contains('\r') { Cow::Owned(to_lf(t)) } else { Cow::Borrowed(t.as_str()) }, None, true),
            None => {
                if c.len > MAX_FILE_BYTES {
                    res.skipped_large.push(c.rel);
                    continue;
                }
                let Some((t, tag)) = read_disk_text(root, &c.rel) else { continue };
                (Cow::Owned(t), Some(tag), false)
            }
        };
        res.files_searched += 1;
        let room = MAX_MATCHES - res.match_count;
        let (matches, more) = find_matches(&matcher, &text, room);
        if more {
            res.truncated = true;
        }
        if !matches.is_empty() {
            res.match_count += matches.len();
            res.files.push(FileMatches { path: c.rel, matches, tag, buffer });
        }
    }
    Ok(res)
}

/// Line index of a text: byte offset of each line start.
struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        Self { text, starts }
    }

    /// 0-based line index of a byte offset.
    fn line_of(&self, offset: usize) -> usize {
        self.starts.partition_point(|&s| s <= offset) - 1
    }

    fn line_text(&self, line: usize) -> &'a str {
        let start = self.starts[line];
        let end = self.starts.get(line + 1).map_or(self.text.len(), |&s| s - 1);
        &self.text[start..end]
    }

    /// (1-based line, 1-based UTF-16 column) of a byte offset.
    fn position(&self, offset: usize) -> (usize, usize) {
        let line = self.line_of(offset);
        let col = utf16_len(&self.text[self.starts[line]..offset]);
        (line + 1, col + 1)
    }
}

fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Matches in `text`, at most `max`; the flag says whether there were more.
pub fn find_matches(m: &Matcher, text: &str, max: usize) -> (Vec<SearchMatch>, bool) {
    let lines = Lines::new(text);
    let mut out = Vec::new();
    for (start, end) in m.find(text) {
        if out.len() >= max {
            return (out, true);
        }
        let (line, column) = lines.position(start);
        let (end_line, end_column) = lines.position(end);
        let (preview, preview_from, preview_to) = preview(&lines, start, end);
        out.push(SearchMatch { line, column, end_line, end_column, preview, preview_from, preview_to });
    }
    (out, false)
}

/// The match's line for the result list, cut around the match if long; leading whitespace dropped.
fn preview(lines: &Lines, start: usize, end: usize) -> (String, usize, usize) {
    let li = lines.line_of(start);
    let line_start = lines.starts[li];
    let text = lines.line_text(li);
    let from = start - line_start;
    let to = (end - line_start).min(text.len());
    let indent = text.len() - text.trim_start().len();
    let from_char = text[..from].chars().count();
    let len_chars = text[from..to].chars().count();
    let total = text.chars().count();
    // Start of the window in chars.
    let mut w0 = text[..indent.min(from)].chars().count();
    let mut prefix = "";
    if total - w0 > PREVIEW_CHARS && from_char > w0 + PREVIEW_BEFORE {
        w0 = from_char - PREVIEW_BEFORE;
        prefix = "…";
    }
    let w1 = (w0 + PREVIEW_CHARS).max(from_char + len_chars.min(PREVIEW_CHARS)).min(total);
    let window: String = text.chars().skip(w0).take(w1 - w0).collect();
    let suffix = if w1 < total { "…" } else { "" };
    let before: String = text.chars().skip(w0).take(from_char - w0).collect();
    let shown_match: String = text.chars().skip(from_char).take(len_chars.min(w1.saturating_sub(from_char))).collect();
    let pf = utf16_len(prefix) + utf16_len(&before);
    let pt = pf + utf16_len(&shown_match);
    (format!("{prefix}{window}{suffix}"), pf, pt)
}

/// A match picked for replacing, by where it starts.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct MatchAt {
    pub line: usize,
    pub column: usize,
}

/// A regex replacement as the regex crate wants it. As typed, `$1mm` would
/// mean a group named “1mm” and `$n$` one named “n”, both empty: text would
/// vanish from every file. Here `$1` is always group 1, `${name}` a named
/// group and `$$` a dollar sign; any other `$` (LaTeX math) stays as it is.
fn group_template(replacement: &str) -> String {
    let mut out = String::with_capacity(replacement.len() + 8);
    let mut rest = replacement;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            out.push_str("${");
            out.push_str(&after[..digits]);
            out.push('}');
            rest = &after[digits..];
        } else if let Some(end) = after.strip_prefix('{').and_then(|a| a.find('}')) {
            out.push_str(&rest[i..i + end + 3]);
            rest = &after[end + 2..];
        } else {
            out.push_str("$$");
            rest = after.strip_prefix('$').unwrap_or(after);
        }
    }
    out.push_str(rest);
    out
}

/// `text` with the matches replaced (all, or only those starting at `only`).
/// In regex mode `$1` / `${name}` in `replacement` insert groups.
/// Fails if one of `only` isn't a match any more (the text changed since the search).
pub fn replace_text(m: &Matcher, text: &str, replacement: &str, only: Option<&[MatchAt]>) -> Result<(String, usize)> {
    let lines = Lines::new(text);
    let wanted: Option<HashSet<MatchAt>> = only.map(|o| o.iter().copied().collect());
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut count = 0;
    let mut found: HashSet<MatchAt> = HashSet::new();
    let replacement = to_lf(replacement);
    let template = if m.literal { String::new() } else { group_template(&replacement) };
    for caps in m.re.captures_iter(text) {
        let whole = caps.get(0).expect("group 0 always matches");
        if whole.is_empty() {
            continue;
        }
        if let Some(w) = &wanted {
            let (line, column) = lines.position(whole.start());
            let at = MatchAt { line, column };
            if !w.contains(&at) {
                continue;
            }
            found.insert(at);
        }
        out.push_str(&text[last..whole.start()]);
        if m.literal {
            out.push_str(NoExpand(&replacement).0);
        } else {
            caps.expand(&template, &mut out);
        }
        last = whole.end();
        count += 1;
    }
    if let Some(w) = &wanted {
        if found.len() != w.len() {
            return Err(AppError::new(ErrorSource::App, "The text changed since the search")
                .hint("Nothing was replaced. Search again, then replace."));
        }
    }
    out.push_str(&text[last..]);
    Ok((out, count))
}

/// An editor buffer after [`replace_text`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextReplaced {
    pub text: String,
    pub count: usize,
}

/// `text` with `\n` line breaks, without copying when it has no `\r`.
pub fn to_lf_owned(text: String) -> String {
    if text.contains('\r') {
        to_lf(&text)
    } else {
        text
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceTarget {
    pub path: String,
    /// The file's content tag as searched; the file is left alone if it changed since.
    pub expected: Option<String>,
    /// Only these matches; all when absent.
    pub only: Option<Vec<MatchAt>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replaced {
    pub path: String,
    /// The file as it was on disk (exact bytes as text, line endings kept), for undo.
    pub original: String,
    /// Content tag of the new file on disk (undo checks it is still unchanged).
    pub tag: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotReplaced {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceOutcome {
    pub replaced: Vec<Replaced>,
    pub failed: Vec<NotReplaced>,
}

/// Replaces in files on disk (files without unsaved edits; the editor
/// replaces in its own buffers). Each file is written atomically and only if
/// it is unchanged since the search. Line endings are kept.
pub fn replace_in_files(root: &Path, q: &SearchQuery, replacement: &str, targets: &[ReplaceTarget]) -> Result<ReplaceOutcome> {
    let m = Matcher::new(q)?;
    let mut res = ReplaceOutcome::default();
    for t in targets {
        match replace_file(root, &m, replacement, t) {
            Ok(Some(r)) => res.replaced.push(r),
            Ok(None) => {}
            Err(e) => res.failed.push(NotReplaced { path: t.path.clone(), reason: e.title }),
        }
    }
    Ok(res)
}

fn replace_file(root: &Path, m: &Matcher, replacement: &str, t: &ReplaceTarget) -> Result<Option<Replaced>> {
    let abs = project::resolve(root, &t.path)?;
    let bytes = fs::read(&abs).map_err(|e| AppError::io("read", &abs, e))?;
    if let Some(expected) = &t.expected {
        if &project::content_tag(&bytes) != expected {
            return Err(AppError::new(ErrorSource::FileSystem, "Changed on disk since the search; search again"));
        }
    }
    let raw = String::from_utf8(bytes).map_err(|_| AppError::new(ErrorSource::FileSystem, "Not a UTF-8 text file"))?;
    let crlf = raw.contains("\r\n");
    let text = to_lf(&raw);
    let (new, count) = replace_text(m, &text, replacement, t.only.as_deref())?;
    if count == 0 {
        return Ok(None);
    }
    let new = if crlf { new.replace('\n', "\r\n") } else { new };
    project::write_text(root, &t.path, &new)?;
    Ok(Some(Replaced { path: t.path.clone(), original: raw, tag: project::content_tag(new.as_bytes()), count }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(query: &str) -> SearchQuery {
        SearchQuery { query: query.into(), ..Default::default() }
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("kerntex-search-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(root: &Path, rel: &str, content: impl AsRef<[u8]>) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    fn paths(r: &SearchResults) -> Vec<&str> {
        r.files.iter().map(|f| f.path.as_str()).collect()
    }

    #[test]
    fn plain_case_and_whole_word() {
        let text = "Label label LABEL labels\n\\ref{x} \\refx";
        let count = |s: SearchQuery| find_matches(&Matcher::new(&s).unwrap(), text, 100).0.len();
        assert_eq!(count(q("label")), 4);
        assert_eq!(count(SearchQuery { case_sensitive: true, ..q("label") }), 2);
        assert_eq!(count(SearchQuery { whole_word: true, ..q("label") }), 3);
        // Words that start with a backslash: no \b before it.
        assert_eq!(count(SearchQuery { whole_word: true, ..q("\\ref") }), 1);
        // Regex characters are literal in plain mode.
        assert_eq!(count(q("{x}")), 1);
        assert_eq!(count(q(".")), 0);
    }

    #[test]
    fn regex_mode_and_invalid_patterns() {
        let m = Matcher::new(&SearchQuery { regex: true, ..q(r"\\(sub)*section\{([^}]*)\}") }).unwrap();
        let (hits, _) = find_matches(&m, "\\section{A}\n\\subsubsection{B}", 10);
        assert_eq!(hits.iter().map(|h| (h.line, h.column)).collect::<Vec<_>>(), vec![(1, 1), (2, 1)]);
        let err = Matcher::new(&SearchQuery { regex: true, ..q("foo(") }).err().unwrap();
        assert_eq!(err.title, "The regular expression isn't valid");
        assert!(err.detail.unwrap().contains("unclosed group"));
        assert!(Matcher::new(&q("")).is_err());
        // Anchors work per line; empty matches are skipped.
        let m = Matcher::new(&SearchQuery { regex: true, ..q("^%.*$") }).unwrap();
        assert_eq!(find_matches(&m, "a\n% c\nb % d", 10).0.len(), 1);
        let m = Matcher::new(&SearchQuery { regex: true, ..q("x*") }).unwrap();
        assert_eq!(find_matches(&m, "abc", 10).0.len(), 0);
    }

    #[test]
    fn columns_count_utf16_and_previews_highlight_the_match() {
        let m = Matcher::new(&q("größe")).unwrap();
        let (hits, _) = find_matches(&m, "  😀 Die Größe\n", 10);
        let h = &hits[0];
        // 😀 is two UTF-16 units: "  😀 Die " = 2 + 2 + 5 = 9 → column 10.
        assert_eq!((h.line, h.column, h.end_line, h.end_column), (1, 10, 1, 15));
        // Indentation dropped from the preview.
        assert_eq!(h.preview, "😀 Die Größe");
        let units: Vec<u16> = h.preview.encode_utf16().collect();
        assert_eq!(String::from_utf16(&units[h.preview_from..h.preview_to]).unwrap(), "Größe");
    }

    #[test]
    fn long_lines_are_cut_around_the_match() {
        let line = format!("{}needle{}", "a".repeat(500), "b".repeat(500));
        let m = Matcher::new(&q("needle")).unwrap();
        let h = &find_matches(&m, &line, 1).0[0];
        assert!(h.preview.starts_with('…') && h.preview.ends_with('…'));
        assert!(h.preview.chars().count() <= PREVIEW_CHARS + 2);
        let units: Vec<u16> = h.preview.encode_utf16().collect();
        assert_eq!(String::from_utf16(&units[h.preview_from..h.preview_to]).unwrap(), "needle");
        assert_eq!(h.column, 501);
    }

    #[test]
    fn multi_line_regex_matches_report_their_end() {
        let m = Matcher::new(&SearchQuery { regex: true, ..q(r"end\n\\begin") }).unwrap();
        let h = &find_matches(&m, "x\n\\end\n\\begin{y}", 5).0[0];
        assert_eq!((h.line, h.column, h.end_line, h.end_column), (2, 2, 3, 7));
    }

    #[test]
    fn replace_all_some_and_with_groups() {
        let m = Matcher::new(&q("fig")).unwrap();
        assert_eq!(replace_text(&m, "fig Fig fig", "$1x", None).unwrap(), ("$1x $1x $1x".to_string(), 3));
        let only = [MatchAt { line: 1, column: 5 }];
        assert_eq!(replace_text(&m, "fig Fig fig", "img", Some(&only)).unwrap(), ("fig img fig".to_string(), 1));
        // A position that isn't a match any more: nothing is replaced.
        let stale = [MatchAt { line: 1, column: 2 }];
        assert!(replace_text(&m, "fig Fig fig", "img", Some(&stale)).is_err());
        let m = Matcher::new(&SearchQuery { regex: true, case_sensitive: true, ..q(r"\\ref\{(\w+)\}") }).unwrap();
        assert_eq!(replace_text(&m, "see \\ref{intro}.", r"\cref{$1}", None).unwrap().0, "see \\cref{intro}.");
    }

    #[test]
    fn regex_replacements_keep_text_after_a_dollar_sign() {
        let m = Matcher::new(&SearchQuery { regex: true, ..q(r"(\d+)cm") }).unwrap();
        // A group followed by letters is still that group ...
        assert_eq!(replace_text(&m, "5cm und 12cm", "$1mm", None).unwrap().0, "5mm und 12mm");
        // ... and LaTeX's dollar signs stay.
        assert_eq!(replace_text(&m, "5cm", "$n$ = ${1} mm, $$5", None).unwrap().0, "$n$ = 5 mm, $5");
        assert_eq!(replace_text(&m, "5cm", "a$", None).unwrap().0, "a$");
        assert_eq!(replace_text(&m, "5cm", "${unclosed", None).unwrap().0, "${unclosed");
    }

    #[test]
    fn project_search_respects_gitignore_and_skips_binaries_and_build_output() {
        let root = tmp("walk");
        write(&root, ".gitignore", "ignored/\n*.bak\n!keep.bak\n");
        write(&root, "main.tex", "\\section{Needle}\n");
        write(&root, "kapitel/einführung 😀.tex", "Eine needle hier.\r\nZweite Zeile needle\r\n");
        write(&root, "ignored/x.tex", "needle");
        write(&root, "old.bak", "needle");
        write(&root, "keep.bak", "needle");
        write(&root, ".kerntex/out/main.log", "needle");
        write(&root, ".git/config", "needle");
        write(&root, "main.aux", "needle");
        write(&root, "figure.png", b"\x89PNG needle");
        write(&root, "data.bin", b"needle\0\0");
        write(&root, ".latexmkrc", "# needle");
        write(&root, "latin1.tex", b"needle \xe4");
        let r = search(&root, &q("needle"), &HashMap::new()).unwrap();
        assert_eq!(paths(&r), vec![".latexmkrc", "kapitel/einführung 😀.tex", "keep.bak", "main.tex"]);
        // CRLF files: columns as in the editor (no \r), tag of the bytes on disk.
        let f = &r.files[1];
        assert_eq!(f.matches.iter().map(|m| (m.line, m.column)).collect::<Vec<_>>(), vec![(1, 6), (2, 14)]);
        assert_eq!(f.tag.as_deref(), Some(project::content_tag(&fs::read(root.join(&f.path)).unwrap()).as_str()));
        assert!(!f.matches[1].preview.contains('\r'));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unsaved_buffers_replace_the_disk_text() {
        let root = tmp("buffers");
        write(&root, "a.tex", "old text");
        write(&root, "b.tex", "needle on disk");
        let buffers = HashMap::from([("a.tex".to_string(), "needle typed\r\n".to_string()), ("b.tex".to_string(), "gone".to_string())]);
        let r = search(&root, &q("needle"), &buffers).unwrap();
        assert_eq!(paths(&r), vec!["a.tex"]);
        assert!(r.files[0].buffer && r.files[0].tag.is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn large_projects_are_capped() {
        let root = tmp("large");
        for i in 0..30 {
            write(&root, &format!("ch{i:02}.tex"), "x\n".repeat(300));
        }
        write(&root, "huge.tex", vec![b'x'; (MAX_FILE_BYTES + 1) as usize]);
        let r = search(&root, &q("x"), &HashMap::new()).unwrap();
        assert!(r.truncated);
        assert_eq!(r.match_count, MAX_MATCHES);
        assert_eq!(r.files.iter().map(|f| f.matches.len()).sum::<usize>(), MAX_MATCHES);
        let r = search(&root, &q("nothing"), &HashMap::new()).unwrap();
        assert_eq!(r.skipped_large, vec!["huge.tex"]);
        assert_eq!(r.files_searched, 30);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn replace_in_files_keeps_line_endings_and_refuses_changed_files() {
        let root = tmp("replace");
        write(&root, "a.tex", "fig one\r\nfig two\r\n");
        write(&root, "b.tex", "fig");
        let tag_a = project::content_tag(&fs::read(root.join("a.tex")).unwrap());
        let targets = vec![
            ReplaceTarget { path: "a.tex".into(), expected: Some(tag_a), only: None },
            ReplaceTarget { path: "b.tex".into(), expected: Some("0-00000000".into()), only: None },
        ];
        let out = replace_in_files(&root, &q("fig"), "img", &targets).unwrap();
        assert_eq!(fs::read_to_string(root.join("a.tex")).unwrap(), "img one\r\nimg two\r\n");
        assert_eq!(out.replaced.len(), 1);
        assert_eq!(out.replaced[0].count, 2);
        assert_eq!(out.replaced[0].original, "fig one\r\nfig two\r\n");
        assert_eq!(out.replaced[0].tag, project::content_tag(b"img one\r\nimg two\r\n"));
        assert_eq!(out.failed.len(), 1);
        assert_eq!(fs::read_to_string(root.join("b.tex")).unwrap(), "fig");
        // Paths outside the project are refused.
        let out =
            replace_in_files(&root, &q("fig"), "x", &[ReplaceTarget { path: "../evil.tex".into(), expected: None, only: None }]).unwrap();
        assert_eq!(out.failed.len(), 1);
        let _ = fs::remove_dir_all(&root);
    }
}
