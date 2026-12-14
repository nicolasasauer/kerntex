//! Spell checking for the prose of LaTeX documents, in German and English.
//!
//! The tokenizer knows enough LaTeX to leave out what isn't prose: commands,
//! math, comments, the preamble, the arguments of `\ref`, `\cite`, `\label`,
//! `\usepackage` and friends, and environments like `equation`, `verbatim` or
//! `lstlisting`. Words are checked against bundled Hunspell dictionaries
//! (`src-tauri/dictionaries`, read by `spellbook`) plus the project's own
//! word list in `.kerntex/dictionary.txt`.
//!
//! The checker sits behind [`Speller::check_text`], so a grammar checker such
//! as LanguageTool can be added next to it later.

use super::error::{AppError, ErrorSource, Result};
use super::project::{self, BUILD_DIR};
use super::settings::{self, magic_comment};
use serde::{Deserialize, Serialize};
use spellbook::Dictionary;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

/// The project's own words, one per line, in `.kerntex/`.
pub const PROJECT_DICTIONARY: &str = "dictionary.txt";
/// Most suggestions shown for a word.
const MAX_SUGGESTIONS: usize = 6;
/// The cache of checked words is cleared when it grows beyond this.
const MAX_CACHE: usize = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Lang {
    #[serde(rename = "de-DE")]
    De,
    #[serde(rename = "en-US")]
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::De => "de-DE",
            Lang::En => "en-US",
        }
    }

    /// Accepts language codes (`de`, `de-AT`, `en_GB`) and the language names
    /// babel and polyglossia use (`ngerman`, `english`, `british`). Regional
    /// variants are checked with the one dictionary each language has.
    pub fn parse(s: &str) -> Option<Lang> {
        let s = s.trim().to_ascii_lowercase().replace('_', "-");
        match s.split('-').next().unwrap_or("") {
            "de" | "deutsch" | "german" | "ngerman" | "austrian" | "naustrian" | "swissgerman" | "nswissgerman" => Some(Lang::De),
            "en" | "english" | "american" | "usenglish" | "british" | "ukenglish" | "canadian" | "australian" | "newzealand" => {
                Some(Lang::En)
            }
            _ => None,
        }
    }

    /// The other of the two languages there are dictionaries for.
    pub fn other(self) -> Lang {
        match self {
            Lang::De => Lang::En,
            Lang::En => Lang::De,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Lang::De => "German",
            Lang::En => "English",
        }
    }

    fn files(self) -> (&'static str, &'static str) {
        match self {
            Lang::De => (include_str!("../../dictionaries/de-DE/de-DE.aff"), include_str!("../../dictionaries/de-DE/de-DE.dic")),
            Lang::En => (include_str!("../../dictionaries/en-US/en-US.aff"), include_str!("../../dictionaries/en-US/en-US.dic")),
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Which language a document is checked in; `None` means not at all.
///
/// In order: `% !TEX spellcheck = …` in the file or its main file (`off`, or a
/// language KernTeX has no dictionary for, turns checking off), the project
/// setting, the language babel or polyglossia sets up, then `fallback` (the
/// app's language).
pub fn resolve_lang(text: &str, preamble: Option<&str>, project: Option<&str>, fallback: Option<&str>) -> Option<Lang> {
    if let Some(v) = magic_comment(text, "spellcheck").or_else(|| preamble.and_then(|p| magic_comment(p, "spellcheck"))) {
        return Lang::parse(&v);
    }
    if let Some(v) = project {
        return Lang::parse(v);
    }
    document_lang(text).or_else(|| preamble.and_then(document_lang)).or_else(|| fallback.and_then(Lang::parse))
}

/// The main language babel or polyglossia is set up with, if it's one we check.
pub fn document_lang(text: &str) -> Option<Lang> {
    // polyglossia: \setmainlanguage[variant=british]{english}
    for name in ["setmainlanguage", "setdefaultlanguage"] {
        if let Some((_, arg)) = command_args(text, name).pop() {
            return Lang::parse(&arg);
        }
    }
    // babel: the last language option is the main one, unless `main=` says
    // otherwise. Options given to \documentclass count too.
    let babel = command_args(text, "usepackage").into_iter().rfind(|(_, pkgs)| pkgs.split(',').any(|p| p.trim() == "babel"))?;
    let class_opts = command_args(text, "documentclass").pop().and_then(|(o, _)| o).unwrap_or_default();
    let opts = format!("{class_opts},{}", babel.0.unwrap_or_default());
    let opts: Vec<&str> = opts.split(',').map(str::trim).filter(|o| !o.is_empty()).collect();
    if let Some(main) = opts.iter().find_map(|o| o.strip_prefix("main=")) {
        return Lang::parse(main);
    }
    opts.iter().rev().find_map(|o| (!o.contains('=')).then(|| Lang::parse(o)).flatten())
}

/// `\name[opts]{arg}` occurrences outside comments: (options, argument).
fn command_args(text: &str, name: &str) -> Vec<(Option<String>, String)> {
    let pat = format!("\\{name}");
    let mut out = Vec::new();
    for (at, _) in text.match_indices(&pat) {
        let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        if in_comment(&text[line_start..at]) {
            continue;
        }
        let rest = &text[at + pat.len()..];
        if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue; // a longer command name
        }
        let rest = rest.trim_start();
        let (opts, rest) = match rest.strip_prefix('[') {
            Some(r) => match r.find(']') {
                Some(e) => (Some(r[..e].to_string()), r[e + 1..].trim_start()),
                None => continue,
            },
            None => (None, rest),
        };
        if let Some(arg) = rest.strip_prefix('{').and_then(|r| r.find('}').map(|e| r[..e].trim().to_string())) {
            out.push((opts, arg));
        }
    }
    out
}

/// Whether the line so far contains an unescaped `%`.
fn in_comment(line: &str) -> bool {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'%' => return true,
            _ => i += 1,
        }
    }
    false
}

// --- Tokenizer -------------------------------------------------------------

/// Environments whose content isn't prose.
const SKIP_ENVS: &[&str] = &[
    "equation",
    "align",
    "alignat",
    "aligned",
    "gather",
    "multline",
    "flalign",
    "eqnarray",
    "math",
    "displaymath",
    "split",
    "verbatim",
    "Verbatim",
    "BVerbatim",
    "LVerbatim",
    "alltt",
    "lstlisting",
    "minted",
    "comment",
    "filecontents",
    "tikzpicture",
    "pgfpicture",
    "tikzcd",
    "forest",
    "dmath",
    "dgroup",
];

/// Commands whose mandatory arguments (how many) are names, keys, paths or
/// code rather than prose. Optional `[…]` arguments before them are skipped too.
fn skipped_args(name: &str) -> Option<usize> {
    Some(match name {
        "label" | "ref" | "eqref" | "pageref" | "autoref" | "nameref" | "vref" | "cref" | "Cref" | "labelcref" => 1,
        "cite" | "citep" | "citet" | "citealp" | "citealt" | "citeauthor" | "citeyear" | "citetitle" | "nocite" | "parencite"
        | "Parencite" | "textcite" | "Textcite" | "autocite" | "Autocite" | "footcite" | "fullcite" | "smartcite" | "supercite"
        | "bibitem" => 1,
        "gls" | "Gls" | "glspl" | "Glspl" | "GLS" | "acrshort" | "acrlong" | "acrfull" | "ac" | "acs" | "acl" | "acf" | "acp" | "Ac" => 1,
        "input" | "include" | "includeonly" | "subfile" | "includegraphics" | "includepdf" | "lstinputlisting" | "verbatiminput" => 1,
        "usepackage" | "RequirePackage" | "documentclass" | "bibliography" | "bibliographystyle" | "addbibresource" | "usetikzlibrary" => 1,
        "url" | "href" | "path" | "texttt" | "email" | "hypersetup" | "geometry" | "lstset" | "tikzset" | "pgfplotsset" => 1,
        "color" | "pagecolor" | "textcolor" | "colorbox" | "fcolorbox" => 1,
        "hspace" | "vspace" | "pagestyle" | "thispagestyle" | "pagenumbering" | "linespread" | "si" | "unit" | "num" | "ang" => 1,
        "setlength" | "addtolength" | "setcounter" | "addtocounter" | "fontsize" | "SI" | "qty" | "crefrange" | "mintinline"
        | "inputminted" => 2,
        "newcommand" | "renewcommand" | "providecommand" | "DeclareMathOperator" | "definecolor" | "newcounter" => 2,
        "newenvironment" | "renewenvironment" => 3,
        _ => return None,
    })
}

/// Byte ranges of the words in `text` that should be spell checked.
pub fn words(text: &str) -> Vec<Range<usize>> {
    scan(text).0
}

/// A passage the document marks as written in another language
/// (`\selectlanguage`, `\foreignlanguage`, `otherlanguage`, polyglossia's
/// `\textenglish` and `english` environment). `lang` is None for a language
/// there is no dictionary for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passage {
    pub range: Range<usize>,
    pub lang: Option<Lang>,
}

/// Byte ranges of words.
type Ranges = Vec<Range<usize>>;

/// The words to check, and the passages in a language of their own.
fn scan(text: &str) -> (Vec<Range<usize>>, Vec<Passage>) {
    let mut s = Scanner { t: text, b: text.as_bytes(), i: 0, out: Vec::new(), passages: Vec::new() };
    // The preamble is set-up code; prose starts with the document.
    if let Some(p) = text.find("\\begin{document}") {
        s.i = p + "\\begin{document}".len();
    }
    s.run();
    (s.out, s.passages)
}

/// The language a word at `at` is written in: that of the innermost passage
/// around it (None: one without a dictionary), or `base`.
fn lang_at(passages: &[Passage], at: usize, base: Lang) -> Option<Lang> {
    passages.iter().filter(|p| p.range.contains(&at)).max_by_key(|p| p.range.start).map_or(Some(base), |p| p.lang)
}

struct Scanner<'a> {
    t: &'a str,
    b: &'a [u8],
    i: usize,
    out: Vec<Range<usize>>,
    passages: Vec<Passage>,
}

impl Scanner<'_> {
    fn run(&mut self) {
        while self.i < self.b.len() {
            match self.b[self.i] {
                b'%' => self.skip_line(),
                b'\\' => self.command(),
                b'$' => {
                    let double = self.b.get(self.i + 1) == Some(&b'$');
                    let pat = if double { "$$" } else { "$" };
                    self.skip_past(self.i + pat.len(), pat);
                }
                _ => {
                    let ch = self.ch(self.i);
                    if ch.is_alphabetic() {
                        self.word();
                    } else {
                        self.i += ch.len_utf8();
                    }
                }
            }
        }
    }

    fn ch(&self, at: usize) -> char {
        self.t[at..].chars().next().unwrap_or('\0')
    }

    fn skip_line(&mut self) {
        self.i = self.t[self.i..].find('\n').map_or(self.b.len(), |p| self.i + p + 1);
    }

    /// Spaces, tabs and at most one line break.
    fn skip_ws(&mut self) {
        let mut newline = false;
        while let Some(&c) = self.b.get(self.i) {
            match c {
                b' ' | b'\t' | b'\r' => self.i += 1,
                b'\n' if !newline => {
                    newline = true;
                    self.i += 1;
                }
                _ => break,
            }
        }
    }

    /// Position of `pat` from `from` on, skipping escaped characters; stops at
    /// the end of the paragraph, which neither math nor arguments may cross.
    fn find_in_par(&self, from: usize, pat: &str) -> Option<usize> {
        let mut j = from;
        while j < self.b.len() {
            // Bytes: `j` may stand inside a character (“30°”).
            if self.b[j..].starts_with(pat.as_bytes()) {
                return Some(j);
            }
            match self.b[j] {
                b'\\' => j += 2,
                b'\n' if self.blank_line_after(j) => return None,
                _ => j += 1,
            }
        }
        None
    }

    fn blank_line_after(&self, newline: usize) -> bool {
        let rest = &self.t[newline + 1..];
        let line = rest.split('\n').next().unwrap_or("");
        line.trim().is_empty() && rest.contains('\n')
    }

    /// Jumps past the next `pat`; if the paragraph ends first, only past the opener.
    fn skip_past(&mut self, from: usize, pat: &str) {
        self.i = match self.find_in_par(from, pat) {
            Some(p) => p + pat.len(),
            None => from,
        };
    }

    /// A `{name}` argument at the current position (after spaces), consumed.
    fn name_arg(&mut self) -> Option<&str> {
        self.skip_ws();
        let rest = self.t[self.i..].strip_prefix('{')?;
        let close = rest.find('}')?;
        if rest[..close].contains('\n') {
            return None;
        }
        self.i += close + 2;
        Some(rest[..close].trim())
    }

    /// Where a declaration made at `from` stops holding: at the `}` or
    /// `\end{…}` that closes the group or environment around it.
    fn scope_end(&self, from: usize) -> usize {
        let mut depth = 0usize;
        let mut j = from;
        while j < self.b.len() {
            match self.b[j] {
                b'\\' if self.b[j + 1..].starts_with(b"begin{") => {
                    depth += 1;
                    j += 6;
                    continue;
                }
                b'\\' if self.b[j + 1..].starts_with(b"end{") => {
                    if depth == 0 {
                        return j;
                    }
                    depth -= 1;
                    j += 4;
                    continue;
                }
                b'\\' => j += 1,
                b'%' => {
                    j = self.t[j..].find('\n').map_or(self.b.len(), |p| j + p);
                    continue;
                }
                b'{' => depth += 1,
                b'}' => {
                    if depth == 0 {
                        return j;
                    }
                    depth -= 1;
                }
                _ => {}
            }
            j += 1;
        }
        self.b.len()
    }

    /// The `{…}` group at the current position is a passage in `lang`; the
    /// scan goes on inside it.
    fn passage_group(&mut self, lang: Option<Lang>) {
        self.skip_ws();
        if self.b.get(self.i) != Some(&b'{') {
            return;
        }
        let from = self.i + 1;
        self.passages.push(Passage { range: from..self.scope_end(from), lang });
        self.i = from;
    }

    /// Skips a balanced `{…}` or `[…]` group at the current position.
    /// An unclosed group (still being typed) is skipped to the end of its line.
    fn skip_group(&mut self) -> bool {
        let (open, close) = match self.b.get(self.i) {
            Some(b'{') => (b'{', b'}'),
            Some(b'[') => (b'[', b']'),
            _ => return false,
        };
        let mut depth = 0usize;
        let mut j = self.i;
        while j < self.b.len() {
            let c = self.b[j];
            if c == b'\\' {
                j += 2;
                continue;
            }
            if c == b'\n' && self.blank_line_after(j) {
                break;
            }
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    self.i = j + 1;
                    return true;
                }
            }
            j += 1;
        }
        self.skip_line();
        true
    }

    fn skip_options(&mut self) {
        loop {
            let at = self.i;
            self.skip_ws();
            if self.b.get(self.i) != Some(&b'[') {
                self.i = at;
                return;
            }
            self.skip_group();
        }
    }

    fn command(&mut self) {
        self.i += 1;
        let Some(&c) = self.b.get(self.i) else { return };
        if !c.is_ascii_alphabetic() && c != b'@' {
            match c {
                b'(' => self.skip_past(self.i + 1, "\\)"),
                b'[' => self.skip_past(self.i + 1, "\\]"),
                b'\\' => {
                    // Line break, maybe with a space: \\*[2ex]
                    self.i += 1;
                    if self.b.get(self.i) == Some(&b'*') {
                        self.i += 1;
                    }
                    if self.b.get(self.i) == Some(&b'[') {
                        self.skip_group();
                    }
                }
                _ => self.i += self.ch(self.i).len_utf8(),
            }
            return;
        }
        let start = self.i;
        while self.b.get(self.i).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'@') {
            self.i += 1;
        }
        let name = &self.t[start..self.i];
        if self.b.get(self.i) == Some(&b'*') {
            self.i += 1;
        }
        match name {
            "begin" => self.begin_env(),
            "end" => {
                self.skip_ws();
                self.skip_group();
            }
            "verb" => self.skip_delimited(),
            // babel: from here to the end of the group or environment.
            "selectlanguage" => {
                if let Some(lang) = self.name_arg().map(Lang::parse) {
                    self.passages.push(Passage { range: self.i..self.scope_end(self.i), lang });
                }
            }
            "foreignlanguage" => {
                self.skip_options();
                if let Some(lang) = self.name_arg().map(Lang::parse) {
                    self.passage_group(lang);
                }
            }
            // polyglossia: \textenglish{…}, \textgerman[spelling=old]{…}
            _ if name.len() > 6 && name.starts_with("text") && Lang::parse(&name[4..]).is_some() => {
                self.skip_options();
                self.passage_group(Lang::parse(&name[4..]));
            }
            "lstinline" => {
                self.skip_options();
                if !self.skip_group() {
                    self.skip_delimited();
                }
            }
            "def" | "gdef" | "edef" | "xdef" => {
                // \def\name#1{body}
                if let Some(p) = self.t[self.i..].find('{') {
                    self.i += p;
                    self.skip_group();
                }
            }
            _ => {
                if let Some(n) = skipped_args(name) {
                    self.skip_options();
                    for _ in 0..n {
                        self.skip_ws();
                        self.skip_options();
                        self.skip_ws();
                        if !self.skip_group() {
                            // `\newcommand\foo{…}`: the name may come without braces.
                            if self.b.get(self.i) == Some(&b'\\') {
                                self.i += 1;
                                while self.b.get(self.i).is_some_and(|c| c.is_ascii_alphabetic()) {
                                    self.i += 1;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                } else if self.b.get(self.i) == Some(&b'[') {
                    // Key-value options (`\node[draw=red]`) aren't prose; `\item[Term]` is.
                    let from = self.i;
                    self.skip_group();
                    if !self.t[from..self.i].contains('=') {
                        self.i = from + 1;
                    }
                }
            }
        }
    }

    /// `\verb|…|`: the character after the command closes the code.
    fn skip_delimited(&mut self) {
        let Some(d) = self.t[self.i..].chars().next() else { return };
        if d.is_whitespace() {
            return;
        }
        let from = self.i + d.len_utf8();
        let line_end = self.t[from..].find('\n').map_or(self.b.len(), |p| from + p);
        self.i = self.t[from..line_end].find(d).map_or(line_end, |p| from + p + d.len_utf8());
    }

    fn begin_env(&mut self) {
        self.skip_ws();
        let Some(rest) = self.t[self.i..].strip_prefix('{') else { return };
        let Some(close) = rest.find('}') else {
            self.skip_line();
            return;
        };
        let env = rest[..close].trim();
        self.i += close + 2;
        if SKIP_ENVS.contains(&env.trim_end_matches('*')) {
            let end = format!("\\end{{{env}}}");
            self.i = self.t[self.i..].find(&end).map_or(self.b.len(), |p| self.i + p + end.len());
            return;
        }
        // babel's otherlanguage{name}, polyglossia's \begin{english}: to the \end.
        let lang = match env.trim_end_matches('*') {
            "otherlanguage" => self.name_arg().map(Lang::parse),
            e if e.len() > 2 => Lang::parse(e).map(Some),
            _ => None,
        };
        if let Some(lang) = lang {
            let end = format!("\\end{{{env}}}");
            let to = self.t[self.i..].find(&end).map_or(self.b.len(), |p| self.i + p);
            self.passages.push(Passage { range: self.i..to, lang });
        }
        // Arguments right after: tabular{ll}, figure[htbp], minipage{0.5\textwidth}.
        while matches!(self.b.get(self.i), Some(b'[' | b'{')) {
            self.skip_group();
        }
    }

    fn word(&mut self) {
        let start = self.i;
        while self.i < self.b.len() {
            let ch = self.ch(self.i);
            if ch.is_alphabetic() {
                self.i += ch.len_utf8();
            } else if (ch == '\'' || ch == '’') && self.t[self.i + ch.len_utf8()..].starts_with(char::is_alphabetic) {
                // don't, it's, Peter’s
                self.i += ch.len_utf8();
            } else {
                break;
            }
        }
        if self.is_checkable(start, self.i) {
            self.out.push(start..self.i);
        }
    }

    /// Leaves out what would only give false alarms: single letters,
    /// acronyms and CamelCase, words glued to commands or accents
    /// (`M\"uller`, `Stra\ss{}e`), and parts of URLs and e-mail addresses.
    fn is_checkable(&self, start: usize, end: usize) -> bool {
        let w = &self.t[start..end];
        let mut chars = w.chars();
        if chars.next().is_none() || chars.clone().next().is_none() {
            return false;
        }
        if chars.any(char::is_uppercase) {
            return false;
        }
        let head = &self.t[..start];
        let tail = &self.t[end..];
        let mut back = head.chars().rev();
        let (before, before2) = (back.next(), back.next());
        let mut fwd = tail.chars();
        let (after, after2) = (fwd.next(), fwd.next());
        let symbol = |c: Option<char>| c.is_some_and(|c| matches!(c, '@' | '_' | '^') || c.is_ascii_digit());
        let glued_before = symbol(before)
            || match before {
                // \"u, \'e, \`a, \~n, \=u, \.z
                Some('"' | '\'' | '`' | '~' | '=' | '.') if before2 == Some('\\') => true,
                // babel's "a inside a word: Gr"o"se
                Some('"') => before2.is_some_and(char::is_alphabetic),
                Some('}') => accent_group_before(&head[..head.len() - 1]),
                _ => false,
            };
        let glued_after = symbol(after)
            || match after {
                Some('"') => after2.is_some_and(char::is_alphabetic),
                Some('\\') => accent_command(&tail[1..]),
                _ => false,
            };
        if glued_before || glued_after {
            return false;
        }
        let tok_start = self.t[..start].rfind(char::is_whitespace).map_or(0, |p| p + 1);
        let tok_end = self.t[end..].find(char::is_whitespace).map_or(self.b.len(), |p| end + p);
        let token = &self.t[tok_start..tok_end];
        !(token.contains("://") || token.contains('@') || token.starts_with("www."))
    }
}

/// Commands that make letters: \ss, \o, \ae, and accents with a letter
/// argument (\c{c}, \v{s}).
const LETTER_COMMANDS: &[&str] =
    &["ss", "o", "O", "ae", "AE", "oe", "OE", "aa", "AA", "l", "L", "i", "j", "c", "v", "u", "H", "t", "b", "d", "k", "r"];

/// Whether `s` (the text after a backslash) starts with an accent or letter
/// command, so the word before it continues: `Stra\ss e`, `M\"uller`.
fn accent_command(s: &str) -> bool {
    if s.starts_with(['"', '\'', '`', '^', '~', '=', '.']) {
        return true;
    }
    let name: &str = &s[..s.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(s.len())];
    LETTER_COMMANDS.contains(&name)
}

/// Whether `head` (text before a `}`) ends in an accent's group: `\"{u}`,
/// `\c{c}`, `\ss{}`.
fn accent_group_before(head: &str) -> bool {
    let Some(open) = head.rfind('{') else { return false };
    let inner = &head[open + 1..];
    let mut chars = inner.chars();
    let one_letter = chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none();
    if !inner.is_empty() && !one_letter {
        return false;
    }
    let before = &head[..open];
    before.rfind('\\').is_some_and(|p| before.len() - p <= 3 && accent_command(&before[p + 1..]))
}

// --- Checker ---------------------------------------------------------------

pub struct Speller {
    dicts: [OnceLock<std::result::Result<Dictionary, String>>; 2],
    cache: Mutex<[HashMap<String, bool>; 2]>,
}

/// The one checker the app shares; dictionaries are loaded on first use.
pub fn speller() -> &'static Speller {
    static SPELLER: OnceLock<Speller> = OnceLock::new();
    SPELLER.get_or_init(|| Speller { dicts: Default::default(), cache: Mutex::new(Default::default()) })
}

impl Speller {
    fn dict(&self, lang: Lang) -> Result<&Dictionary> {
        self.dicts[lang.index()]
            .get_or_init(|| {
                let (aff, dic) = lang.files();
                Dictionary::new(aff, dic).map_err(|e| e.to_string())
            })
            .as_ref()
            .map_err(|e| {
                AppError::new(ErrorSource::App, format!("Can't load the {} dictionary", lang.name()))
                    .detail(e.clone())
                    .hint("Spell checking is off for this language. Please report this on GitHub; it's a bug in KernTeX.")
            })
    }

    /// Loads a dictionary ahead of time, so the first check is quick.
    pub fn preload(&self, lang: Lang) {
        let _ = self.dict(lang);
    }

    /// Byte ranges of the misspelled words in `text`. `extra`: words that are
    /// always right (the project dictionary).
    pub fn check_text(&self, text: &str, lang: Lang, extra: &HashSet<String>) -> Result<Vec<Range<usize>>> {
        let (mut all, other) = self.check_text_by_lang(text, lang, extra)?;
        all.extend(other);
        all.sort_by_key(|r| r.start);
        Ok(all)
    }

    /// The misspelled words in `text`: those checked in `lang`, and those in
    /// passages the document marks as the other language, checked in that.
    /// Passages in a language without a dictionary aren't checked.
    pub fn check_text_by_lang(&self, text: &str, lang: Lang, extra: &HashSet<String>) -> Result<(Ranges, Ranges)> {
        let (words, passages) = scan(text);
        let (mut own, mut other) = (Vec::new(), Vec::new());
        for r in words {
            match lang_at(&passages, r.start, lang) {
                Some(l) if l == lang => own.push(r),
                Some(_) => other.push(r),
                None => {}
            }
        }
        let own = self.check_words(text, own, lang, extra)?;
        let other = if other.is_empty() { other } else { self.check_words(text, other, lang.other(), extra)? };
        Ok((own, other))
    }

    fn check_words(&self, text: &str, words: Vec<Range<usize>>, lang: Lang, extra: &HashSet<String>) -> Result<Vec<Range<usize>>> {
        let dict = self.dict(lang)?;
        let mut caches = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let cache = &mut caches[lang.index()];
        if cache.len() > MAX_CACHE {
            cache.clear();
        }
        let mut known = |w: &str| -> bool {
            if let Some(&ok) = cache.get(w) {
                return ok;
            }
            let ok = dict.check(w);
            cache.insert(w.to_string(), ok);
            ok
        };
        let mut out = Vec::new();
        for r in words {
            let raw = &text[r.clone()];
            let w = raw.replace('’', "'");
            if in_extra(extra, &w) || known(&w) {
                continue;
            }
            // Abbreviations: "bzw.", "etc."
            if text[r.end..].starts_with('.') && known(&format!("{w}.")) {
                continue;
            }
            out.push(r);
        }
        Ok(out)
    }

    /// Spelling suggestions for one word, best first.
    pub fn suggest(&self, lang: Lang, word: &str) -> Result<Vec<String>> {
        let mut out = Vec::new();
        self.dict(lang)?.suggest(&word.replace('’', "'"), &mut out);
        out.truncate(MAX_SUGGESTIONS);
        Ok(out)
    }
}

/// The project dictionary also accepts a word at the start of a sentence.
fn in_extra(extra: &HashSet<String>, w: &str) -> bool {
    if extra.contains(w) {
        return true;
    }
    let mut chars = w.chars();
    match chars.next() {
        Some(first) if first.is_uppercase() => extra.contains(&(first.to_lowercase().collect::<String>() + chars.as_str())),
        _ => false,
    }
}

// --- Project ---------------------------------------------------------------

fn dictionary_path() -> String {
    format!("{BUILD_DIR}/{PROJECT_DICTIONARY}")
}

/// The words in `.kerntex/dictionary.txt` (empty if there is none).
pub fn project_words(root: &Path) -> HashSet<String> {
    let Ok(text) = project::read_text(root, &dictionary_path()) else { return HashSet::new() };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string).collect()
}

/// Adds a word to `.kerntex/dictionary.txt`, kept sorted so Git diffs stay small.
pub fn add_project_word(root: &Path, word: &str) -> Result<()> {
    let word = word.trim().replace('’', "'");
    if word.is_empty() || word.contains(char::is_whitespace) || word.starts_with('#') {
        return Err(AppError::new(ErrorSource::App, format!("“{word}” can't be added to the dictionary"))
            .hint("Only single words can be added, without spaces."));
    }
    // Two words added at once (two files checked) must not lose one.
    static ADDING: Mutex<()> = Mutex::new(());
    let _one_at_a_time = ADDING.lock().unwrap_or_else(|e| e.into_inner());

    // Only a missing file is an empty dictionary. One that can't be read
    // (saved as Latin-1 by another editor, locked) is left as it is rather
    // than replaced by the one new word.
    let abs = project::resolve(root, &dictionary_path())?;
    let existing = match std::fs::read(&abs) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| {
            AppError::new(ErrorSource::FileSystem, "The project dictionary isn't saved as UTF-8").hint(format!(
                "Open {} in the editor it was changed with and save it as UTF-8, then add the word again.",
                dictionary_path()
            ))
        })?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => DICTIONARY_HEADER.to_string(),
        Err(e) => return Err(AppError::io("read", &abs, e)),
    };
    let existing = existing.strip_prefix('\u{feff}').unwrap_or(&existing);
    // The user's own comments stay, above the sorted words.
    let (comments, mut words): (Vec<&str>, Vec<&str>) =
        existing.lines().map(str::trim).filter(|l| !l.is_empty()).partition(|l| l.starts_with('#'));
    if words.contains(&word.as_str()) {
        return Ok(());
    }
    words.push(&word);
    words.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b)));
    words.dedup();
    let text: String = comments.iter().chain(&words).flat_map(|l| [l, "\n"]).collect();
    project::write_text(root, &dictionary_path(), &text)
}

const DICTIONARY_HEADER: &str = "# Words the spell checker accepts in this project, one per line.\n# Written by KernTeX (\"Add to project dictionary\"); you can edit it.\n";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpellResult {
    /// The language the file was checked in; None: spell checking is off for it.
    pub language: Option<Lang>,
    /// Misspelled words as [from, to) in UTF-16 code units (editor positions).
    pub misspelled: Vec<[u32; 2]>,
    /// Those of them in a passage of the other language (`\foreignlanguage` …):
    /// suggestions for these come from the other dictionary.
    pub other: Vec<[u32; 2]>,
}

/// Checks `text`, the editor's content of `path`. `main_file` is the
/// project's main document, whose preamble may set the language; `fallback`
/// is the app's language.
pub fn check_file(root: &Path, path: &str, text: &str, main_file: Option<&str>, fallback: Option<&str>) -> Result<SpellResult> {
    let project_settings = settings::load(root);
    let main = settings::tex_root(root, path).or_else(|| main_file.map(str::to_string)).or(project_settings.main_file.clone());
    let preamble = main.and_then(|m| {
        let main_text = if m == path { text.to_string() } else { project::read_text(root, &m).ok()? };
        Some(expand_preamble(root, &m, &main_text))
    });
    let Some(lang) = resolve_lang(text, preamble.as_deref(), project_settings.spell_language.as_deref(), fallback) else {
        return Ok(SpellResult { language: None, misspelled: Vec::new(), other: Vec::new() });
    };
    let (mut ranges, other) = speller().check_text_by_lang(text, lang, &project_words(root))?;
    ranges.extend(other.iter().cloned());
    ranges.sort_by_key(|r| r.start);
    Ok(SpellResult { language: Some(lang), misspelled: to_utf16(text, &ranges), other: to_utf16(text, &other) })
}

/// The preamble of `main` (everything before `\begin{document}`) with the
/// files it pulls in through `\input` / `\include` spliced in, so babel or
/// polyglossia set up in e.g. `macros.tex` is found. Paths are resolved like
/// LaTeX does: relative to the main file's folder, `.tex` added when missing.
fn expand_preamble(root: &Path, main: &str, main_text: &str) -> String {
    let dir = main.rfind('/').map_or("", |i| &main[..=i]);
    let mut seen = HashSet::from([main.to_string()]);
    let mut out = String::new();
    splice_inputs(root, dir, main_text, 0, &mut seen, &mut out);
    out
}

fn splice_inputs(root: &Path, dir: &str, text: &str, depth: usize, seen: &mut HashSet<String>, out: &mut String) {
    let text = text.find("\\begin{document}").map_or(text, |e| &text[..e]);
    // An included file goes in just before the line that includes it.
    for line in text.split_inclusive('\n') {
        for name in ["\\input", "\\include"] {
            let Some(at) = line.find(name) else { continue };
            let rest = &line[at + name.len()..];
            if in_comment(&line[..at]) || rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                continue;
            }
            let Some(arg) = rest.trim_start().strip_prefix('{').and_then(|r| r.find('}').map(|e| r[..e].trim())) else {
                continue;
            };
            let mut rel = format!("{dir}{arg}");
            if !rel.ends_with(".tex") {
                rel.push_str(".tex");
            }
            if depth >= 4 || !seen.insert(rel.clone()) {
                continue;
            }
            if let Ok(sub) = project::read_text(root, &rel) {
                out.push('\n');
                splice_inputs(root, dir, &sub, depth + 1, seen, out);
                out.push('\n');
            }
        }
        out.push_str(line);
    }
}

/// Converts sorted, non-overlapping byte ranges to UTF-16 offsets.
fn to_utf16(text: &str, ranges: &[Range<usize>]) -> Vec<[u32; 2]> {
    let mut out = Vec::with_capacity(ranges.len());
    let (mut byte, mut pos) = (0usize, 0u32);
    let mut advance = |to: usize| {
        pos += text[byte..to].chars().map(|c| c.len_utf16() as u32).sum::<u32>();
        byte = to;
        pos
    };
    for r in ranges {
        let from = advance(r.start);
        let to = advance(r.end);
        out.push([from, to]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn checked(text: &str) -> Vec<&str> {
        words(text).into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn tokenizer_skips_latex() {
        let t = r"\documentclass{article}\usepackage{amsmath}
\begin{document}
\section{Einleitung} Text mit $x^2 + \alpha$ und \(a+b\) sowie
\[ E = mc^2 \] % ein Kommentar
Siehe \ref{fig:plot} und \cite[S.~3]{knuth84}, \label{sec:intro}
\begin{equation} f(x) = sin x \end{equation}
\begin{figure}[htbp] \includegraphics[width=0.5\textwidth]{bilder/plot.png} \end{figure}
\begin{lstlisting} print(foo) \end{lstlisting} \verb|code here| Ende\\[2ex] fertig
\textbf{fett} \emph{kursiv} \url{https://example.org} \texttt{main.tex}
\end{document}";
        assert_eq!(checked(t), ["Einleitung", "Text", "mit", "und", "sowie", "Siehe", "und", "Ende", "fertig", "fett", "kursiv"]);
    }

    #[test]
    fn tokenizer_leaves_out_false_alarms() {
        let t = "LaTeX PDF iPhone a M\\\"uller Stra\\ss{}e caf\\'e mail@example.org www.kerntex.org https://x.y don't Peter’s 3D 2nd";
        assert_eq!(checked(t), ["don't", "Peter’s"]);
        let t = "Fran\\c{c}ois Gr\"o\"se \\\"{u}ber Ende\\\\ Zeile Text\\footnote{Notiz} \"zitiert\" \\textbf{fett}";
        assert_eq!(checked(t), ["Ende", "Zeile", "Text", "Notiz", "zitiert", "fett"]);
    }

    #[test]
    fn adding_a_word_keeps_what_is_in_the_dictionary() {
        let root = std::env::temp_dir().join(format!("kerntex-spell-dict-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(".kerntex")).unwrap();
        let file = root.join(".kerntex/dictionary.txt");

        // Edited by hand: a BOM, Windows line endings, the user's own comment.
        fs::write(&file, "\u{feff}# Fachbegriffe der Arbeit\r\nZeta\r\n\r\nalpha\r\n").unwrap();
        assert!(project_words(&root).contains("Zeta") && !project_words(&root).iter().any(|w| w.starts_with('\u{feff}')));
        add_project_word(&root, "Kernteks").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap().replace("\r\n", "\n"), "# Fachbegriffe der Arbeit\nalpha\nKernteks\nZeta\n");

        // Saved as Latin-1 by another editor: refused, and the file stays as it is.
        let latin1 = b"Gr\xf6\xdfe\nalpha\n";
        fs::write(&file, latin1).unwrap();
        assert!(add_project_word(&root, "neu").is_err());
        assert_eq!(fs::read(&file).unwrap(), latin1);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn tokenizer_survives_umlauts_in_and_after_math() {
        assert_eq!(checked("Winkel $\\alpha = 30°$ hier"), ["Winkel", "hier"]);
        assert_eq!(checked("Also \\(a \\cdot ä\\) und \\[ö = 1\\] weiter"), ["Also", "und", "weiter"]);
        // A lone dollar sign with umlauts after it in the paragraph.
        assert_eq!(checked("Preis $5 für mehr Größe\n\nNeuer Absatz"), ["Preis", "für", "mehr", "Größe", "Neuer", "Absatz"]);
    }

    #[test]
    fn tokenizer_survives_unfinished_input() {
        // Still typing: an unclosed $ or argument must not hide the rest of the text.
        assert_eq!(checked("Preis $5 und mehr\n\nNeuer Absatz"), ["Preis", "und", "mehr", "Neuer", "Absatz"]);
        assert_eq!(checked("siehe \\ref{fig\nweiter hier"), ["siehe", "weiter", "hier"]);
        assert_eq!(checked("\\begin{equation} x = 1"), Vec::<&str>::new());
        assert_eq!(checked("\\item[Begriff] Erklärung \\node[draw=red] Knoten"), ["Begriff", "Erklärung", "Knoten"]);
        assert_eq!(checked("\\newcommand{\\foo}[1]{bar #1} \\newcommand\\baz{qux} danach"), ["danach"]);
    }

    #[test]
    fn passages_in_another_language() {
        let lang = |text: &str, word: &str| lang_at(&scan(text).1, text.find(word).unwrap(), Lang::De);
        // The language's name is not a word of the text.
        assert_eq!(checked("\\selectlanguage{english} Hello"), ["Hello"]);
        assert_eq!(
            checked("\\foreignlanguage{english}{Hello there} und\n\\begin{otherlanguage}{french}Bonjour\\end{otherlanguage}"),
            ["Hello", "there", "und", "Bonjour"]
        );

        let t = "Eins \\foreignlanguage{english}{two \\emph{three}} vier \\textenglish{five} sechs";
        assert_eq!(lang(t, "Eins"), Some(Lang::De));
        assert_eq!(lang(t, "two"), Some(Lang::En));
        assert_eq!(lang(t, "three"), Some(Lang::En));
        assert_eq!(lang(t, "vier"), Some(Lang::De));
        assert_eq!(lang(t, "five"), Some(Lang::En));
        assert_eq!(lang(t, "sechs"), Some(Lang::De));

        // \selectlanguage holds to the end of its environment or group, not of the file.
        let t = "\\begin{abstract}\n\\selectlanguage{english}\nAn \\emph{abstract} here.\n\\end{abstract}\nDanach {\\selectlanguage{french} bonjour} weiter";
        assert_eq!(lang(t, "abstract} here"), Some(Lang::En));
        assert_eq!(lang(t, "here"), Some(Lang::En));
        assert_eq!(lang(t, "Danach"), Some(Lang::De));
        assert_eq!(lang(t, "bonjour"), None);
        assert_eq!(lang(t, "weiter"), Some(Lang::De));
        // At the top level it holds until the next one.
        let t = "Text \\selectlanguage{english} more \\selectlanguage{ngerman} wieder";
        assert_eq!(lang(t, "Text"), Some(Lang::De));
        assert_eq!(lang(t, "more"), Some(Lang::En));
        assert_eq!(lang(t, "wieder"), Some(Lang::De));

        let t = "Vor \\begin{otherlanguage*}{british}inside\\end{otherlanguage*} nach \\begin{english}poly\\end{english} Ende";
        assert_eq!(lang(t, "inside"), Some(Lang::En));
        assert_eq!(lang(t, "nach"), Some(Lang::De));
        assert_eq!(lang(t, "poly"), Some(Lang::En));
        assert_eq!(lang(t, "Ende"), Some(Lang::De));
        // Still being typed: nothing to trip over.
        for t in [
            "\\selectlanguage",
            "\\selectlanguage{",
            "\\foreignlanguage{english}",
            "\\foreignlanguage{english}{open",
            "\\begin{otherlanguage}",
            "\\textenglish",
        ] {
            let _ = scan(t);
        }
    }

    #[test]
    fn an_english_abstract_in_a_german_thesis() {
        let none = HashSet::new();
        let text = "Das Haus ist groß.\n\\begin{abstract}\\selectlanguage{english}\nThe house is very lrage.\n\\end{abstract}\nDas Hasu ist \\foreignlanguage{french}{très grande} und schön.";
        let (own, other) = speller().check_text_by_lang(text, Lang::De, &none).unwrap();
        assert_eq!(own.into_iter().map(|r| &text[r]).collect::<Vec<_>>(), ["Hasu"]);
        assert_eq!(other.into_iter().map(|r| &text[r]).collect::<Vec<_>>(), ["lrage"]);
        assert_eq!(
            speller().check_text(text, Lang::De, &none).unwrap().into_iter().map(|r| &text[r]).collect::<Vec<_>>(),
            ["lrage", "Hasu"]
        );
    }

    #[test]
    fn languages() {
        assert_eq!(Lang::parse("de-AT"), Some(Lang::De));
        assert_eq!(Lang::parse("en_GB"), Some(Lang::En));
        assert_eq!(Lang::parse("ngerman"), Some(Lang::De));
        assert_eq!(Lang::parse("off"), None);
        assert_eq!(Lang::parse("fr-FR"), None);

        assert_eq!(document_lang("\\usepackage[english,ngerman]{babel}"), Some(Lang::De));
        assert_eq!(document_lang("\\usepackage[ngerman,main=english]{babel}"), Some(Lang::En));
        assert_eq!(document_lang("\\documentclass[ngerman]{scrartcl}\n\\usepackage{babel}"), Some(Lang::De));
        assert_eq!(document_lang("%\\usepackage[ngerman]{babel}\n"), None);
        assert_eq!(document_lang("\\setmainlanguage[variant=british]{english}"), Some(Lang::En));
        assert_eq!(document_lang("\\usepackage[french]{babel}"), None);

        let babel_de = "\\usepackage[ngerman]{babel}";
        assert_eq!(resolve_lang("% !TEX spellcheck = en-US\n", Some(babel_de), None, None), Some(Lang::En));
        assert_eq!(resolve_lang("text", Some("% !TEX spellcheck = off\n"), None, Some("en")), None);
        assert_eq!(resolve_lang("text", Some(babel_de), Some("en-US"), None), Some(Lang::En));
        assert_eq!(resolve_lang("text", Some(babel_de), None, Some("en")), Some(Lang::De));
        assert_eq!(resolve_lang("text", None, None, Some("en-GB")), Some(Lang::En));
        assert_eq!(resolve_lang("text", None, None, None), None);
    }

    #[test]
    fn checks_german_and_english() {
        let none = HashSet::new();
        let bad = |text: &str, lang| -> Vec<String> {
            speller().check_text(text, lang, &none).unwrap().into_iter().map(|r| text[r].to_string()).collect()
        };
        assert_eq!(
            bad("Die Straße führt über den Fluss. Das Hasu ist groß, bzw. sehr groß. Donaudampfschifffahrt und Häuser.", Lang::De),
            ["Hasu"]
        );
        assert_eq!(bad("The quick brown fox doesn't jump over teh lazy dog's tail.", Lang::En), ["teh"]);
        let extra: HashSet<String> = ["kerntex".to_string()].into();
        assert!(speller().check_text("kerntex Kerntex", Lang::En, &extra).unwrap().is_empty());
        assert!(speller().suggest(Lang::En, "teh").unwrap().contains(&"the".to_string()));
        assert!(speller().suggest(Lang::De, "Hasu").unwrap().contains(&"Haus".to_string()));
    }

    /// `cargo test --release --lib timing -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn timing_5000_lines() {
        let para = "Die Ergebnisse der Messung zeigen, dass die Temperatur $T$ mit der Zeit steigt \\cite{knuth84}.\n";
        let text = format!("\\begin{{document}}\n{}\\end{{document}}", para.repeat(5000));
        let none = HashSet::new();
        for round in 0..3 {
            let t = std::time::Instant::now();
            let bad = speller().check_text(&text, Lang::De, &none).unwrap();
            eprintln!("round {round}: {} bytes, {} misspelled, {:?}", text.len(), bad.len(), t.elapsed());
        }
    }

    #[test]
    fn utf16_offsets() {
        let text = "Grüße 😀 Wort";
        let r = [0..text.find(' ').unwrap(), text.find("Wort").unwrap()..text.len()];
        assert_eq!(to_utf16(text, &r), [[0, 5], [9, 13]]);
    }

    #[test]
    fn project_dictionary_and_check_file() {
        let root = std::env::temp_dir().join(format!("kerntex-spell-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        project::write_text(
            &root,
            "main.tex",
            "\\documentclass{article}\n\\usepackage[ngerman]{babel}\n\\begin{document}\n\\input{kapitel}\n\\end{document}\n",
        )
        .unwrap();
        let chapter = "Das Kernteks ist schön. Ein Fehlr.";
        let r = check_file(&root, "kapitel.tex", chapter, Some("main.tex"), Some("en-US")).unwrap();
        assert_eq!(r.language, Some(Lang::De), "language comes from the main file's babel");
        assert_eq!(r.misspelled, [[4, 12], [28, 33]]);

        add_project_word(&root, "Kernteks").unwrap();
        add_project_word(&root, "abc").unwrap();
        add_project_word(&root, "Kernteks").unwrap();
        assert!(add_project_word(&root, "zwei Wörter").is_err());
        let file = fs::read_to_string(root.join(".kerntex/dictionary.txt")).unwrap();
        assert!(file.ends_with("abc\nKernteks\n"), "{file}");
        let r = check_file(&root, "kapitel.tex", chapter, Some("main.tex"), None).unwrap();
        assert_eq!(r.misspelled, [[28, 33]]);

        // babel set up in a file the main file \input's; the main file itself too
        project::write_text(&root, "macros.tex", "\\usepackage[english]{babel}\n").unwrap();
        let thesis =
            "\\documentclass{thesisclass}\n%\\input{nothing}\n\\input{macros}\n\\begin{document}\n\\input{kapitel}\n\\end{document}\n";
        project::write_text(&root, "thesis.tex", thesis).unwrap();
        let r = check_file(&root, "kapitel.tex", "Hello world", Some("thesis.tex"), Some("de-DE")).unwrap();
        assert_eq!(r.language, Some(Lang::En), "babel from \\input{{macros}}");
        let r = check_file(&root, "thesis.tex", thesis, Some("thesis.tex"), Some("de-DE")).unwrap();
        assert_eq!(r.language, Some(Lang::En), "the main file itself");

        let off = check_file(&root, "x.tex", "% !TEX spellcheck = off\nFehlr", None, None).unwrap();
        assert_eq!(off, SpellResult { language: None, misspelled: vec![], other: vec![] });
        fs::remove_dir_all(root).ok();
    }
}
