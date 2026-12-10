//! Project-wide index of `\label{…}` names and `.bib` keys, used for
//! `\ref` / `\cite` autocompletion, and of the keys the documents cite.

use super::project::{self, FileNode};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LabelRef {
    pub name: String,
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CiteRef {
    pub key: String,
    /// Entry type, e.g. `article`.
    pub kind: String,
    /// Title if found, for the completion detail.
    pub title: Option<String>,
    /// Family names of the authors (editors if there are none); a trailing
    /// `others` stays as it is.
    pub authors: Vec<String>,
    pub year: Option<String>,
    pub file: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRefs {
    pub labels: Vec<LabelRef>,
    pub citations: Vec<CiteRef>,
    /// Keys cited in `.tex` / `.typ` files (`\cite{…}`, `@key`), each once.
    pub cited: Vec<String>,
}

const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// A whole reference-manager library (Zotero, JabRef …) with abstracts easily
/// outgrows the limit for source files.
const MAX_BIB_BYTES: u64 = 32 * 1024 * 1024;

pub fn scan(root: &Path, tree: &[FileNode]) -> ProjectRefs {
    let mut refs = ProjectRefs::default();
    let (mut cited, mut typst_refs) = (Vec::new(), Vec::new());
    let mut files = Vec::new();
    collect(tree, &mut files);
    for rel in files {
        let Ok(abs) = project::resolve(root, &rel) else { continue };
        let is_bib = rel.to_lowercase().ends_with(".bib");
        let limit = if is_bib { MAX_BIB_BYTES } else { MAX_FILE_BYTES };
        if abs.metadata().map(|m| m.len() > limit).unwrap_or(true) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&abs) else { continue };
        if is_bib {
            refs.citations.extend(bib_entries(&text, &rel));
        } else if rel.to_lowercase().ends_with(".typ") {
            refs.labels.extend(typst_labels(&text, &rel));
            typst_refs.extend(typst_cites(&text));
        } else {
            refs.labels.extend(labels(&text, &rel));
            cited.extend(latex_cites(&text));
        }
    }
    // `@name` in Typst is a reference to a label or a citation.
    cited.extend(typst_refs.into_iter().filter(|k| !refs.labels.iter().any(|l| &l.name == k)));
    for key in cited {
        if !refs.cited.contains(&key) {
            refs.cited.push(key);
        }
    }
    refs
}

/// Keys in `\cite{a,b}`, `\parencite[p. 3]{a}`, `\textcites{a}{b}`, `\nocite{a}` …
pub fn latex_cites(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let code = strip_comment(line);
        let mut rest = code;
        while let Some(i) = rest.find('\\') {
            rest = &rest[i + 1..];
            let name_len = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
            let name = rest[..name_len].to_ascii_lowercase();
            rest = &rest[name_len..];
            if !name.contains("cite") {
                continue;
            }
            // `\cites`-style commands take several key groups.
            let several = name.ends_with("cites");
            loop {
                rest = rest.trim_start_matches(|c: char| c == '*' || c.is_whitespace());
                if let Some(opt) = rest.strip_prefix('[') {
                    rest = opt.find(']').map_or("", |j| &opt[j + 1..]);
                } else if let Some(arg) = rest.strip_prefix('{') {
                    let Some(j) = arg.find('}') else { break };
                    out.extend(arg[..j].split(',').map(str::trim).filter(|k| !k.is_empty() && *k != "*").map(str::to_string));
                    rest = &arg[j + 1..];
                    if !several {
                        break;
                    }
                } else if let Some(opt) = rest.strip_prefix('(').filter(|_| several) {
                    rest = opt.find(')').map_or("", |j| &opt[j + 1..]);
                } else {
                    break;
                }
            }
        }
    }
    out
}

fn typst_key_len(s: &str) -> usize {
    let len = s.find(|c: char| !(c.is_alphanumeric() || "-_.:".contains(c))).unwrap_or(s.len());
    // A trailing '.' or ':' ends the sentence, not the key.
    len - s[..len].chars().rev().take_while(|c| *c == '.' || *c == ':').count()
}

/// Typst: `@key`, `#cite(<key>)`, `#cite(label("key"))`. `@name` may also be
/// a reference to a label; [`scan`] sorts those out.
pub fn typst_cites(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let code = line.split("//").next().unwrap_or(line);
        for (i, _) in code.match_indices('@') {
            let before = code[..i].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let rest = &code[i + 1..];
            let len = typst_key_len(rest);
            if len > 0 && rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
                out.push(rest[..len].to_string());
            }
        }
        for (i, _) in code.match_indices("cite(") {
            let arg = &code[i + 5..];
            if let Some(label) = arg.strip_prefix('<') {
                let len = typst_key_len(label);
                if len > 0 && label[len..].starts_with('>') {
                    out.push(label[..len].to_string());
                }
            } else if let Some(quoted) = arg.strip_prefix("label(\"") {
                if let Some(end) = quoted.find('"') {
                    out.push(quoted[..end].to_string());
                }
            }
        }
    }
    out
}

fn collect(nodes: &[FileNode], out: &mut Vec<String>) {
    for n in nodes {
        if n.is_dir {
            collect(&n.children, out);
        } else {
            let l = n.name.to_lowercase();
            if l.ends_with(".tex") || l.ends_with(".bib") || l.ends_with(".ltx") || l.ends_with(".typ") {
                out.push(n.path.clone());
            }
        }
    }
}

pub fn labels(text: &str, file: &str) -> Vec<LabelRef> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let code = strip_comment(line);
        let mut rest = code;
        while let Some(pos) = rest.find("\\label{") {
            let after = &rest[pos + 7..];
            if let Some(end) = after.find('}') {
                let name = after[..end].trim();
                if !name.is_empty() {
                    out.push(LabelRef { name: name.to_string(), file: file.to_string(), line: i as u32 + 1 });
                }
                rest = &after[end..];
            } else {
                break;
            }
        }
    }
    out
}

pub fn bib_entries(text: &str, file: &str) -> Vec<CiteRef> {
    let mut out: Vec<CiteRef> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        rest = &rest[at + 1..];
        let Some(brace) = rest.find(['{', '(']) else { break };
        let kind = rest[..brace].trim().to_lowercase();
        if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_alphabetic()) || matches!(kind.as_str(), "comment" | "string" | "preamble") {
            continue;
        }
        let body = &rest[brace + 1..];
        let Some(comma) = body.find(',') else { continue };
        let key = body[..comma].trim();
        if key.is_empty() || key.contains(char::is_whitespace) {
            continue;
        }
        // Fields: look within this entry only (up to its closing brace).
        let entry_end = entry_len(body, &rest[brace..=brace]);
        let entry = &body[..entry_end];
        let title = field(entry, "title").map(|t| clean(&t));
        let authors = field(entry, "author").or_else(|| field(entry, "editor")).map(|a| family_names(&a)).unwrap_or_default();
        // biblatex writes `date = {2020-03-01}` instead of `year`.
        let year = field(entry, "year").or_else(|| field(entry, "date")).and_then(|y| first_year(&y));
        out.push(CiteRef { key: key.to_string(), kind, title, authors, year, file: file.to_string() });
        rest = &body[comma..];
    }
    out
}

/// Length of an entry's body (after its opening `{` or `(`): up to the
/// matching closing bracket. Unbalanced (a typo): up to the next `@` at the
/// start of a line, indented or not.
fn entry_len(body: &str, open: &str) -> usize {
    let (open, close) = if open == "(" { (b'(', b')') } else { (b'{', b'}') };
    let mut depth = 1usize;
    for (i, &b) in body.as_bytes().iter().enumerate() {
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
    }
    body.lines()
        .scan(0usize, |pos, line| {
            let start = *pos;
            *pos += line.len() + 1;
            Some((start, line))
        })
        .skip(1)
        .find(|(_, line)| line.trim_start().starts_with('@'))
        .map_or(body.len(), |(start, _)| start)
}

/// The raw value of a field: `{…}`, `"…"` or a bare word like `1984`.
fn field(entry: &str, name: &str) -> Option<String> {
    // ASCII lowercasing keeps byte offsets valid for `entry`.
    let lower = entry.to_ascii_lowercase();
    let mut search = 0;
    while let Some(p) = lower[search..].find(name) {
        let idx = search + p;
        search = idx + name.len();
        let before_ok = idx == 0 || !lower.as_bytes()[idx - 1].is_ascii_alphanumeric();
        let after = lower[search..].trim_start();
        if !before_ok || !after.starts_with('=') {
            continue;
        }
        let raw = entry[entry.len() - after.len() + 1..].trim_start();
        let quoted = raw.starts_with('"');
        if !quoted && !raw.starts_with('{') {
            let end = raw.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(raw.len());
            return Some(raw[..end].to_string());
        }
        // The value ends at the matching brace, or at a quote outside braces
        // (`{\"o}` doesn't end it).
        let v = &raw[1..];
        let mut depth = 0i32;
        let end = v.char_indices().find(|&(_, c)| {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if quoted {
                depth == 0 && c == '"'
            } else {
                depth < 0
            }
        })?;
        return Some(v[..end.0].to_string());
    }
    None
}

/// A field value as readable text: common accents decoded, braces dropped,
/// whitespace collapsed.
fn clean(value: &str) -> String {
    const ACCENTS: [(char, &str, &str); 5] = [
        ('"', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
        ('\'', "aeiouycnszAEIOUCS", "áéíóúýćńśźÁÉÍÓÚĆŚ"),
        ('`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        ('^', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        ('~', "anoANO", "ãñõÃÑÕ"),
    ];
    let mut text = value.replace("{\\ss}", "ß").replace("\\ss{}", "ß");
    for (mark, plain, accented) in ACCENTS {
        if !text.contains(&format!("\\{mark}")) {
            continue;
        }
        for (p, a) in plain.chars().zip(accented.chars()) {
            // `\"{o}` and `\"o`
            text = text.replace(&format!("\\{mark}{{{p}}}"), &a.to_string()).replace(&format!("\\{mark}{p}"), &a.to_string());
        }
    }
    let text: String = text.chars().filter(|c| *c != '{' && *c != '}').collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Split at `separator` outside braces, so `{Barnes and Noble}` stays whole.
fn split_top(value: &str, separator: impl Fn(char) -> bool) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0i32, 0, Vec::new());
    for (i, c) in value.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            c if depth == 0 && separator(c) => {
                out.push(&value[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&value[start..]);
    out
}

/// `Knuth, Donald E. and Leslie Lamport` → `Knuth`, `Lamport`.
fn family_names(value: &str) -> Vec<String> {
    let words: Vec<&str> = split_top(value, char::is_whitespace).into_iter().filter(|w| !w.is_empty()).collect();
    words
        .split(|w| w.eq_ignore_ascii_case("and"))
        .filter_map(|name| {
            let name = name.join(" ");
            let parts = split_top(&name, |c| c == ',');
            let family = if parts.len() > 1 { parts[0] } else { split_top(&name, char::is_whitespace).last().copied().unwrap_or("") };
            Some(clean(family)).filter(|f| !f.is_empty())
        })
        .collect()
}

/// The first four-digit run, e.g. from `2020-03-01`.
fn first_year(value: &str) -> Option<String> {
    value.split(|c: char| !c.is_ascii_digit()).find(|part| part.len() == 4).map(str::to_string)
}

/// Typst labels: `<name>` after headings, figures, equations …
pub fn typst_labels(text: &str, file: &str) -> Vec<LabelRef> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let code = line.split("//").next().unwrap_or(line);
        let b = code.as_bytes();
        let mut j = 0;
        while j < b.len() {
            if b[j] == b'<' {
                let rest = &code[j + 1..];
                let len = rest.find(|c: char| !(c.is_alphanumeric() || "-_.:".contains(c))).unwrap_or(rest.len());
                // A label must be closed directly by '>' and start with a letter.
                // `cite(<key>)` / `ref(<label>)` use a label; they don't define one.
                let argument = code[..j].trim_end().ends_with('(');
                if len > 0 && !argument && rest[len..].starts_with('>') && rest.starts_with(|c: char| c.is_alphabetic()) {
                    out.push(LabelRef { name: rest[..len].to_string(), file: file.to_string(), line: i as u32 + 1 });
                    j += len + 2;
                    continue;
                }
            }
            j += 1;
        }
    }
    out
}

fn strip_comment(line: &str) -> &str {
    let b = line.as_bytes();
    for i in 0..b.len() {
        if b[i] == b'%' && (i == 0 || b[i - 1] != b'\\') {
            return &line[..i];
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_labels() {
        let l = labels("\\section{A}\\label{sec:a}\n% \\label{commented}\n\\label{eq:1} and \\label{eq:2}", "main.tex");
        let names: Vec<_> = l.iter().map(|l| (l.name.as_str(), l.line)).collect();
        assert_eq!(names, vec![("sec:a", 1), ("eq:1", 3), ("eq:2", 3)]);
    }

    /// Indented entries used to run to the end of the file: `a` got `b`'s year.
    #[test]
    fn indented_bib_entries_stay_apart() {
        let e = bib_entries("  @article{a, title={A}}\n  @book{b, year=2001, title={B}}\n", "refs.bib");
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].year, None);
        assert_eq!(e[1].year.as_deref(), Some("2001"));
    }

    #[test]
    fn finds_bib_entries() {
        let bib = "@comment{ignore}\n@Book{knuth84,\n  title = {The {\\TeX}book},\n  year=1984}\n@article(lamport, title = \"LaTeX\" )\n@string{x = \"y\"}";
        let e = bib_entries(bib, "refs.bib");
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].key, "knuth84");
        assert_eq!(e[0].kind, "book");
        assert_eq!(e[0].title.as_deref(), Some("The \\TeXbook"));
        assert_eq!(e[1].key, "lamport");
        assert_eq!(e[1].title.as_deref(), Some("LaTeX"));
    }

    #[test]
    fn reads_authors_and_year() {
        let bib = r#"@article{a, author = {Knuth, Donald E. and Leslie Lamport and others}, year = 1984, title = {A}}
@book{b, editor = {{World Health Organization}}, date = {2020-03-01}}
@misc{c, author = "M{\"u}ller, J{\'e} and Wei{\ss}, Eva", urldate = {2024-01-01}}
@misc{d, title = {İstanbul ẞ}, author = {Ada Lovelace}}"#;
        let e = bib_entries(bib, "refs.bib");
        let got: Vec<_> = e.iter().map(|e| (e.authors.join("|"), e.year.as_deref())).collect();
        assert_eq!(
            got,
            vec![
                ("Knuth|Lamport|others".to_string(), Some("1984")),
                ("World Health Organization".to_string(), Some("2020")),
                ("Müller|Weiß".to_string(), None),
                ("Lovelace".to_string(), None),
            ]
        );
        assert_eq!(e[3].title.as_deref(), Some("İstanbul ẞ"));
    }

    #[test]
    fn finds_latex_cites() {
        let tex = "See \\cite{a, b} and \\parencite[see][p. 3]{c}.\n\\textcites(pre)(post)[1]{d}[2]{e} \\nocite{*}\n% \\cite{commented}\n\\Citet*{f}\\ref{nope}\\cite";
        assert_eq!(latex_cites(tex), ["a", "b", "c", "d", "e", "f"]);
    }

    #[test]
    fn finds_typst_cites() {
        let typ = "As @knuth84 shows, see @lamport94[p. 3].\nmail me@example.com // @commented\n#cite(<iso:216>) #cite(label(\"odd key\")) @fig:one";
        assert_eq!(typst_cites(typ), ["knuth84", "lamport94", "fig:one", "iso:216", "odd key"]);
        // A key used in #cite(<…>) is not a label of the document.
        assert!(typst_labels("#cite(<knuth84>) #ref(<x>)\n= Intro <intro>", "a.typ").iter().map(|l| l.name.as_str()).eq(["intro"]));
    }

    #[test]
    fn finds_typst_labels() {
        let l = typst_labels("= Intro <sec:intro>\n$ a < b > c $\n#figure(image(\"x.png\")) <fig-x> // <commented>\n", "main.typ");
        let names: Vec<_> = l.iter().map(|l| (l.name.as_str(), l.line)).collect();
        assert_eq!(names, vec![("sec:intro", 1), ("fig-x", 3)]);
    }
}
