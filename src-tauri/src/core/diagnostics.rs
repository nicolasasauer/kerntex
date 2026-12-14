//! Turns raw TeX / Tectonic output into structured, actionable diagnostics.
//!
//! Two input formats are handled:
//! * Tectonic's console output: `error: main.tex:12: Undefined control sequence`
//! * A classic TeX `.log` written with `-file-line-error`:
//!   `./main.tex:12: Undefined control sequence.` followed by `l.12 \foo`,
//!   plus `LaTeX Warning: ... on input line 12.` style warnings.

use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub severity: Severity,
    /// Who reported it: "LaTeX", "Tectonic", "BibTeX", "Biber", "latexmk", a package name …
    pub source: String,
    /// Project-relative file, if known.
    pub file: Option<String>,
    pub line: Option<u32>,
    /// 1-based column and end position, where the engine reports them (Typst does).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
    pub message: String,
    /// Plain-language explanation and fix.
    pub hint: Option<String>,
    /// Ways to fix it with one click, best first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fixes: Vec<Fix>,
}

/// A fix the editor can apply for the user.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Fix {
    /// Change the project's text: every edit is applied, as one undoable step per file.
    Edit { label: String, edits: Vec<TextEdit> },
    /// Load a package in the main file's preamble.
    AddPackage { label: String, package: String },
    /// Compile this project with another engine.
    UseEngine {
        label: String,
        engine: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        flavor: Option<String>,
    },
    /// Let this project's documents run programs (latexmk's `-shell-escape`),
    /// after the user confirms; compiles with latexmk if it doesn't already.
    AllowShellEscape { label: String },
}

/// Replace `old` (which must still be there) between two positions of a project
/// file. Lines are 1-based, columns 1-based in UTF-16 units, as the editor counts.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TextEdit {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
    pub old: String,
    pub new: String,
}

/// Tectonic console output (stderr + stdout).
pub fn parse_tectonic(output: &str) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let lines: Vec<&str> = output.lines().collect();
    // The external program Tectonic started last (biber, bibtex, xdvipdfmx …),
    // for errors that don't name it ("program not found").
    let mut tool: Option<&str> = None;
    // The output file Tectonic is writing (`note: Writing `x` (2 KiB)`), for a write error right after.
    let mut writing: Option<&str> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_end();
        if let Some(t) = external_tool(line) {
            tool = Some(t);
        }
        if let Some(name) = line.strip_prefix("note: Writing `").and_then(|r| r.rsplit_once("` (")).map(|(n, _)| n) {
            writing = Some(name);
            i += 1;
            continue;
        }
        // Tectonic prints the TeX warnings of every pass. Those of an earlier pass
        // are often stale (undefined refs and citations widen lines until BibTeX
        // has run); real ones are printed again by the final pass.
        if line.starts_with("note: Rerunning TeX") {
            out.retain(|d: &Diagnostic| !(d.severity == Severity::Warning && d.file.is_some()));
            i += 1;
            continue;
        }
        let (severity, rest) = if let Some(r) = line.strip_prefix("error: ") {
            (Severity::Error, r)
        } else if let Some(r) = line.strip_prefix("warning: ") {
            (Severity::Warning, r)
        } else {
            i += 1;
            continue;
        };
        // Continuation lines: indented context, and "caused by:" (indented or not).
        let mut message = rest.to_string();
        let mut j = i + 1;
        while j < lines.len() && (lines[j].starts_with("    ") || lines[j].starts_with("caused by: ")) && !lines[j].trim().is_empty() {
            if let Some(cause) = lines[j].trim().strip_prefix("caused by: ") {
                message = format!("{message}: {cause}");
            }
            j += 1;
        }
        if is_null_device_probe(rest) {
            // A package finding out the operating system, see `is_null_device_probe`.
        } else if let Some(blocked) = blocked_access(rest, &message, writing.take().filter(|_| severity == Severity::Error)) {
            push(&mut out, Severity::Error, "KernTeX".into(), None, None, blocked);
        } else if severity == Severity::Warning && is_font_request(rest) {
            // XeTeX reporting each font it loads, not a problem.
        } else if let Some((file, ln, msg)) = split_console_line(rest) {
            message = msg.to_string();
            push(&mut out, severity, source_for(&message, "LaTeX"), Some(file), Some(ln), message);
        } else if is_program_missing(&message) {
            let program = tool.unwrap_or("an external program");
            let source = match program {
                "biber" => "Biber",
                "bibtex" => "BibTeX",
                _ => "Tectonic",
            };
            push(&mut out, severity, source.to_string(), None, None, format!("Couldn't run {program}: program not found"));
        } else if !is_tectonic_noise(&message) {
            // xdvipdfmx's notes about the fonts it embeds: nothing the document can change.
            let severity = if severity == Severity::Warning && is_font_embedding_note(&message) { Severity::Info } else { severity };
            let source = if message.contains("biber") {
                "Biber"
            } else if message.contains("bibtex") {
                "BibTeX"
            } else {
                "Tectonic"
            };
            push(&mut out, severity, source.to_string(), None, None, message);
        }
        i = j;
    }
    // "The engine failed" only repeats a real error reported above.
    if out.iter().any(|d| d.severity == Severity::Error && d.file.is_some()) {
        out.retain(|d| !(d.file.is_none() && is_engine_gave_up(&d.message)));
    }
    finish(out)
}

/// `[file:line: ]Requested font "…" at 10.95pt` (also split over two lines,
/// leaving `libertine.sty:308:` alone) and its `-> name` follow-up.
fn is_font_request(rest: &str) -> bool {
    let msg = split_console_line(rest).map(|(_, _, m)| m).unwrap_or(rest).trim();
    msg.is_empty()
        || msg.starts_with("Requested font")
        || msg.starts_with("-> ")
        || (msg.ends_with(':') && split_console_line(&format!("{msg} x")).is_some())
}

/// The helper program a Tectonic line says it runs or failed to run.
fn external_tool(line: &str) -> Option<&'static str> {
    let l = line.to_lowercase();
    if !(l.starts_with("note:") || l.starts_with("error:") || l.starts_with("warning:")) {
        return None;
    }
    ["biber", "bibtex", "xdvipdfmx", "makeindex"].into_iter().find(|t| l.contains(t))
}

/// Windows says "program not found", Unix "No such file or directory (os error 2)".
fn is_program_missing(msg: &str) -> bool {
    let m = msg.to_lowercase();
    m.contains("program not found") || (m.contains("failed to") && m.contains("os error 2"))
}

/// Prefix of the message for a file the engine's sandbox kept it from.
const BLOCKED: &str = "Blocked by the sandbox: the document tried to";

/// A read or write the engine's sandbox (core/sandbox.rs) refused, in plain words.
///
/// `rest` is the error line, `message` it with its causes, `writing` the
/// output file Tectonic was writing just before an error.
fn blocked_access(rest: &str, message: &str, writing: Option<&str>) -> Option<String> {
    // "access denied" is localized; the OS error numbers aren't.
    if !(message.contains("(os error 5)") || message.contains("(os error 183)")) {
        return None;
    }
    if let Some(name) = rest.strip_prefix("open of input ").and_then(|r| r.strip_suffix(" failed")) {
        return Some(format!("{BLOCKED} read “{name}”, which is outside the project"));
    }
    // Tectonic names the output relative to the build folder: `out\../../x`.
    let name = writing?;
    let shown = name.rsplit_once("\\../").map_or(name.to_string(), |(_, r)| format!("../{r}"));
    Some(format!("{BLOCKED} write “{shown}”, which is outside the build folder"))
}

/// Start of the message for a program a package wanted to run (shell escape).
pub(crate) const SHELL_ESCAPE_REFUSED: &str = "Shell escape is off, so this command wasn't run:";

/// `runsystem(mkdir x)...disabled.` (also `...disabled (restricted).`) → "mkdir x".
fn refused_shell_command(line: &str) -> Option<&str> {
    let rest = line.trim_end().strip_prefix("runsystem(")?;
    let (command, tail) = rest.rsplit_once(")...")?;
    tail.starts_with("disabled").then_some(command)
}

/// A message that only says shell escape is off: TeX's refusals, shellesc's and
/// ifplatform's notes about it, and a package's error that it needs it.
pub(crate) fn is_about_shell_escape(d: &Diagnostic) -> bool {
    let m = d.message.to_lowercase();
    m.starts_with(&SHELL_ESCAPE_REFUSED.to_lowercase())
        || m.contains("shell escape")
        || m.contains("shell-escape")
        || m.contains("write18")
        || (d.source == "ifplatform" && m.contains("windows or *nix"))
}

/// When a package stops the build because it needs shell escape, the notes
/// leading up to it (`Shell escape disabled`, `runsystem(…)…disabled`,
/// ifplatform's guesses) only say the same: they go, and the error says why.
/// Without such an error they stay, as notes.
pub fn fold_shell_escape(diags: &mut Vec<Diagnostic>) {
    let needed = diags.iter().any(|d| d.severity == Severity::Error && is_about_shell_escape(d));
    if needed {
        diags.retain(|d| d.severity == Severity::Error || !is_about_shell_escape(d));
        return;
    }
    for d in diags.iter_mut().filter(|d| d.severity == Severity::Warning && is_about_shell_escape(d)) {
        d.severity = Severity::Info;
        d.hint.get_or_insert_with(|| SHELL_ESCAPE_HINT.to_string());
    }
    diags.sort_by_key(|d| d.severity);
}

const SHELL_ESCAPE_HINT: &str = "A package wanted to run a program on your computer while compiling (shell escape). KernTeX doesn't allow that, so a document can't run programs or touch files outside the project. The package went on without it; if something is missing in the PDF, use a package that works without shell escape.";

/// ifplatform tries to open the Windows null device (`nul:`) to find out the
/// operating system; Windows refuses that kind of open. Harmless.
fn is_null_device_probe(msg: &str) -> bool {
    let m = msg.to_lowercase();
    ["open of input nul:", "open of input nul ", "open of input /dev/null"].iter().any(|p| m.starts_with(p))
}

fn is_engine_gave_up(msg: &str) -> bool {
    msg.starts_with("something bad happened inside") || msg.contains("engine had an unrecoverable error")
}

/// Classic TeX log, written with `-file-line-error` and a long `max_print_line`.
pub fn parse_tex_log(log: &str) -> Vec<Diagnostic> {
    parse_tex_log_in(log, None)
}

/// Like [`parse_tex_log`]. With `root`, files the log names without `./` (as
/// Tectonic does: `(main.tex`, `(chapters/intro`) are recognised as the
/// project's own when they exist there.
pub fn parse_tex_log_in(log: &str, root: Option<&Path>) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut files = FileStack { stack: vec![], root };
    let lines: Vec<&str> = log.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];

        // `./main.tex:12: Undefined control sequence.`
        if let Some((file, ln, msg)) = split_file_line(line) {
            if is_tex_noise(msg) {
                i += 1;
                continue;
            }
            let mut message = msg.trim_end_matches('.').to_string();
            // Append the offending source snippet (`l.12 \foo`) when present.
            if let Some(ctx) = lines[i + 1..].iter().take(8).find(|l| l.starts_with(&format!("l.{ln} "))) {
                let snippet = ctx[format!("l.{ln} ").len()..].trim();
                if !snippet.is_empty() && message.len() < 120 {
                    message = format!("{message} — near “{snippet}”");
                }
            }
            push(&mut out, Severity::Error, source_for(msg, "LaTeX"), Some(file), Some(ln), message);
            i += 1;
            continue;
        }

        // `! LaTeX Error: ...` (no file:line form, e.g. before the first file opened)
        if let Some(msg) = line.strip_prefix("! ") {
            let ln =
                lines[i + 1..].iter().take(10).find_map(|l| l.strip_prefix("l.").and_then(|r| r.split_whitespace().next()?.parse().ok()));
            if !is_tex_noise(msg) {
                push(&mut out, Severity::Error, source_for(msg, "LaTeX"), files.current(), ln, msg.trim_end_matches('.').to_string());
            }
            i += 1;
            continue;
        }

        // Warnings, possibly continued on following lines prefixed by `(pkg)`.
        if let Some((source, msg)) = warning_start(line) {
            let mut message = msg.trim().to_string();
            let mut j = i + 1;
            let cont_prefix = format!("({})", source.to_lowercase());
            while j < lines.len() {
                let l = lines[j].trim_start();
                if l.to_lowercase().starts_with(&cont_prefix) {
                    message.push(' ');
                    message.push_str(l[cont_prefix.len()..].trim());
                    j += 1;
                } else if lines[j].starts_with([' ', '\t']) && !l.is_empty() {
                    // Packages that break the line themselves (ifplatform) indent the rest.
                    if !message.is_empty() {
                        message.push(' ');
                    }
                    message.push_str(l.trim_end());
                    j += 1;
                } else {
                    break;
                }
            }
            // "on input line N" counts lines of the file TeX is reading: a package's
            // own lines say nothing about the project file around it.
            let ln = extract_input_line(&message).filter(|_| files.innermost_is_project());
            let message = strip_input_line(&message);
            let severity = if ["may have changed", "Rerun"].iter().any(|k| message.contains(k)) || is_bibtex_fallback(&message) {
                Severity::Info
            } else {
                Severity::Warning
            };
            push(&mut out, severity, source, files.current(), ln, message);
            files.scan(line);
            i = j;
            continue;
        }

        // `runsystem(mkdir _minted-main)...disabled.`: a package wanted to run a program.
        if let Some(command) = refused_shell_command(line) {
            push(&mut out, Severity::Warning, "LaTeX".into(), files.current(), None, format!("{SHELL_ESCAPE_REFUSED} “{command}”"));
            i += 1;
            continue;
        }

        // Overfull / underfull boxes.
        if line.starts_with("Overfull \\") || line.starts_with("Underfull \\") {
            let ln = line
                .split("at lines ")
                .nth(1)
                .or_else(|| line.split("at line ").nth(1))
                .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
            let severity = if line.starts_with("Overfull") { Severity::Warning } else { Severity::Info };
            let message = line.split(" in paragraph").next().unwrap_or(line).split(" detected at").next().unwrap_or(line).to_string();
            push(&mut out, severity, "LaTeX".into(), files.current(), ln, message);
            i += 1;
            continue;
        }

        files.scan(line);
        i += 1;
    }
    finish(out)
}

/// The overfull-line hint recommends microtype; in a document that loads it
/// already (the build's log names the file), that advice goes.
pub fn drop_advice_already_followed(diags: &mut [Diagnostic], tex_log: &str) {
    if !tex_log.contains("microtype.sty") {
        return;
    }
    for d in diags.iter_mut().filter(|d| d.message.starts_with("Overfull \\hbox")) {
        if let Some(h) = d.hint.as_mut().filter(|h| h.ends_with(OR_MICROTYPE)) {
            h.truncate(h.len() - OR_MICROTYPE.len());
            *h = h.replacen("Rephrase it, allow", "Rephrase it, or allow", 1);
            h.push('.');
        }
    }
}

const OR_MICROTYPE: &str = ", or load \\usepackage{microtype}.";

/// TeX reports a missing package or class on the line it had read up to when
/// it gave up, usually the one *after* `\usepackage{…}`. Point such errors at
/// the package name in the `\usepackage` / `\documentclass` line instead, and
/// select it. `read` returns the text of a project file; when the name can't be
/// found there, TeX's line is kept.
pub fn locate_missing_files(diags: &mut [Diagnostic], mut read: impl FnMut(&str) -> Option<String>) {
    for d in diags.iter_mut() {
        let Some(file) = d.file.clone() else { continue };
        let Some((name, ext)) = missing_file_name(&d.message) else { continue };
        let commands: &[&str] = match ext {
            "sty" => &["\\usepackage", "\\RequirePackage", "\\RequirePackageWithOptions"],
            "cls" => &["\\documentclass", "\\LoadClass", "\\LoadClassWithOptions"],
            _ => continue,
        };
        let Some(text) = read(&file) else { continue };
        if let Some((line, column, end_column)) = find_loaded_name(&text, commands, name) {
            d.line = Some(line);
            d.column = Some(column);
            d.end_line = Some(line);
            d.end_column = Some(end_column);
            // The "near …" snippet showed TeX's line, which is no longer the one meant.
            if let Some(idx) = d.message.find(" — near “") {
                d.message.truncate(idx);
            }
        }
    }
}

/// ``File `foo.sty' not found`` → ("foo", "sty").
fn missing_file_name(msg: &str) -> Option<(&str, &str)> {
    let start = msg.find("File `").or_else(|| msg.find("file `"))? + 6;
    let rest = &msg[start..];
    let end = rest.find('\'')?;
    if !rest[end..].contains("not found") {
        return None;
    }
    let (name, ext) = rest[..end].rsplit_once('.')?;
    (!name.is_empty()).then_some((name, ext))
}

/// Finds `name` in the braced list of the first matching load command
/// (`\usepackage[opts]{a, name, b}`), ignoring comments. Returns the 1-based
/// line and the start/end columns (UTF-16, as the editor counts them).
pub(crate) fn find_loaded_name(text: &str, commands: &[&str], name: &str) -> Option<(u32, u32, u32)> {
    // Blank out comments so `% \usepackage{x}` doesn't count; byte positions stay.
    let mut code = text.as_bytes().to_vec();
    let mut i = 0;
    while i < code.len() {
        if code[i] == b'%' && code[..i].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 0 {
            while i < code.len() && code[i] != b'\n' {
                code[i] = b' ';
                i += 1;
            }
        }
        i += 1;
    }
    let mut best: Option<usize> = None;
    for cmd in commands {
        let cmd = cmd.as_bytes();
        let mut from = 0;
        while let Some(pos) = find_bytes(&code[from..], cmd).map(|p| p + from) {
            from = pos + cmd.len();
            if code.get(from).is_some_and(|b| b.is_ascii_alphabetic()) {
                continue; // a longer command name, e.g. \usepackagex
            }
            if let Some(at) = name_in_args(&code, from, name.as_bytes()) {
                if best.is_none_or(|b| at < b) {
                    best = Some(at);
                }
                break;
            }
        }
    }
    let at = best?;
    let line_start = text[..at].rfind('\n').map_or(0, |p| p + 1);
    let line = text[..at].matches('\n').count() as u32 + 1;
    let column = text[line_start..at].encode_utf16().count() as u32 + 1;
    Some((line, column, column + name.encode_utf16().count() as u32))
}

/// After a command name: skips `[…]` and returns the byte offset of `name` in
/// the following `{…}` list.
fn name_in_args(code: &[u8], mut i: usize, name: &[u8]) -> Option<usize> {
    let skip_ws = |i: &mut usize| {
        while code.get(*i).is_some_and(|b| b.is_ascii_whitespace()) {
            *i += 1;
        }
    };
    skip_ws(&mut i);
    if code.get(i) == Some(&b'[') {
        let mut depth = 0;
        while i < code.len() {
            match code[i] {
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        i += 1;
        skip_ws(&mut i);
    }
    if code.get(i) != Some(&b'{') {
        return None;
    }
    let close = i + code[i..].iter().position(|&b| b == b'}')?;
    let mut item = i + 1;
    for part in code[i + 1..close].split(|&b| b == b',') {
        let lead = part.iter().take_while(|b| b.is_ascii_whitespace()).count();
        let trimmed = part[lead..].trim_ascii_end();
        if trimmed == name {
            return Some(item + lead);
        }
        item += part.len() + 1;
    }
    None
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// BibTeX `.blg` / Biber output: surfaces missing entries and syntax errors.
pub fn parse_bib_log(log: &str, biber: bool) -> Vec<Diagnostic> {
    let src = if biber { "Biber" } else { "BibTeX" };
    let mut out = Vec::new();
    for line in log.lines() {
        let l = line.trim();
        let (sev, msg) = if let Some(m) = l.strip_prefix("Warning--") {
            (Severity::Warning, m)
        } else if let Some(m) = l.split_once("] WARN - ").map(|(_, m)| m) {
            (Severity::Warning, m)
        } else if let Some(m) = l.split_once("] ERROR - ").map(|(_, m)| m) {
            (Severity::Error, m)
        } else if l.starts_with("I couldn't open") || l.contains("---line ") || l.starts_with("I found no ") {
            (Severity::Error, l)
        } else {
            continue;
        };
        push(&mut out, sev, src.into(), None, None, msg.to_string());
    }
    finish(out)
}

/// The `.aux` files Tectonic ran BibTeX on, from its console
/// (`note: Running BibTeX on sections/affidavit.aux ...`), without `.aux`.
pub fn bibtex_runs(console: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in console.lines() {
        let Some(rest) = line.trim().strip_prefix("note: Running BibTeX on ") else { continue };
        let Some(name) = rest.trim_end_matches(" ...").trim().strip_suffix(".aux") else { continue };
        if !out.iter().any(|n| n == name) {
            out.push(name.replace('\\', "/"));
        }
    }
    out
}

/// BibTeX's complaint about an `.aux` file that has no bibliography of its own,
/// as for each `\include`d file.
fn is_no_bibliography_here(line: &str) -> bool {
    ["I found no \\citation commands", "I found no \\bibdata command", "I found no \\bibstyle command"].iter().any(|p| line.starts_with(p))
}

/// The `(There were 3 error messages)` count at the end of a `.blg`.
fn bibtex_error_count(blg: &str) -> usize {
    blg.lines()
        .filter_map(|l| {
            let l = l.trim();
            if l == "(There was 1 error message)" {
                return Some(1);
            }
            l.strip_prefix("(There were ")?.strip_suffix(" error messages)")?.parse().ok()
        })
        .sum()
}

/// Tectonic runs BibTeX on every `.aux` file, also those of `\include`d files,
/// which have no bibliography. BibTeX then complains that it found no
/// `\citation`, `\bibdata` and `\bibstyle`, and Tectonic only says "errors were
/// issued by BibTeX". Adds the real problems of the `.blg` files and drops that
/// summary when it only stands for such complaints. `main` is the `.blg` of the
/// main document, `others` those of the other `.aux` files with their names.
pub fn apply_bibtex_logs(diags: &mut Vec<Diagnostic>, main: Option<&str>, others: &[(String, String)]) {
    let mut found = main.map(|b| parse_bib_log(b, false)).unwrap_or_default();
    let mut only_noise = main.is_some_and(|b| bibtex_error_count(b) == 0);
    for (name, blg) in others {
        let harmless = blg.lines().filter(|l| is_no_bibliography_here(l.trim())).count();
        if bibtex_error_count(blg) == harmless {
            continue;
        }
        only_noise = false;
        for mut d in parse_bib_log(blg, false).into_iter().filter(|d| !is_no_bibliography_here(&d.message)) {
            d.message = format!("{} (in {name}.blg)", d.message);
            found.push(d);
        }
    }
    let concrete = found.iter().any(|d| d.severity == Severity::Error);
    if only_noise || concrete {
        diags.retain(|d| !(d.file.is_none() && d.message.starts_with("errors were issued by BibTeX")));
    }
    for d in found {
        if !diags.contains(&d) {
            diags.push(d);
        }
    }
    diags.sort_by_key(|d| d.severity);
}

/// biblatex asks for another BibTeX run and LaTeX then says "There were undefined
/// references", also when every reference and citation resolved: with
/// `backend=bibtex` and `sorting=none` the request comes back after every run,
/// however many passes follow. Without a concrete undefined reference or
/// citation, both are notes. Call once all diagnostics of a build are collected.
pub fn mark_unconfirmed_reruns(diags: &mut [Diagnostic]) {
    let concrete = diags.iter().any(|d| {
        let m = d.message.as_str();
        (m.starts_with("Reference `") || m.starts_with("Citation ")) && m.contains("undefined")
    });
    if concrete {
        return;
    }
    for d in diags.iter_mut() {
        let m = &d.message;
        if d.severity == Severity::Warning && (m.starts_with("There were undefined references") || m.starts_with("Please (re)run BibTeX")) {
            d.severity = Severity::Info;
            d.hint = Some("No reference or citation is actually undefined: biblatex asks for another BibTeX run anyway. KernTeX already runs BibTeX and LaTeX as often as needed; with backend=bibtex and sorting=none this request comes back after every run. If your citations and the bibliography look right in the PDF, there's nothing to do.".into());
        }
    }
    diags.sort_by_key(|d| d.severity);
}

/// Warnings about files outside the project (a TeX package's `.sty`, `.def` …)
/// are notes: the user can neither open nor change those files. The file goes
/// into the message, and equal messages from several package files become one.
/// `in_project` says whether a project-relative path is one of the project's files.
pub fn mark_foreign_files(diags: &mut Vec<Diagnostic>, in_project: impl Fn(&str) -> bool) {
    let mut out: Vec<(Diagnostic, Vec<String>)> = Vec::new();
    for mut d in std::mem::take(diags) {
        let foreign = d.file.as_deref().filter(|f| !in_project(f)).map(str::to_string);
        let Some(file) = foreign else {
            out.push((d, vec![]));
            continue;
        };
        // A package file with a Latin-1 character (lineno.sty has one in a comment):
        // nothing the user can do, and saving their own files as UTF-8 wouldn't help.
        if d.severity != Severity::Error && d.message.starts_with("Invalid UTF-8") {
            continue;
        }
        d.file = None;
        d.line = None;
        d.column = None;
        d.end_line = None;
        d.end_column = None;
        if d.severity == Severity::Warning {
            d.severity = Severity::Info;
        }
        d.hint = Some(if d.severity == Severity::Error {
            // An error stops the build: never call it harmless. Usually the cause is in the project
            // (a package's options, the order of packages, or code for another TeX engine).
            "TeX stopped inside a TeX package's file. The package itself is rarely broken: usually it's loaded with an option that doesn't fit, after a package it clashes with, or it needs another TeX engine. Look at the packages your document loads and their options; “Raw log” shows which package was loading when it stopped.".into()
        } else {
            "This comes from a file of a TeX package, not from your project, so you can't change it. Usually harmless.".into()
        });
        let key = |x: &Diagnostic| (x.severity, x.source.clone(), without_digits(&x.message));
        match out.iter_mut().find(|(g, files)| !files.is_empty() && key(g) == key(&d)) {
            Some((_, files)) => {
                if !files.contains(&file) {
                    files.push(file);
                }
            }
            None => out.push((d, vec![file])),
        }
    }
    *diags = out
        .into_iter()
        .map(|(mut d, files)| {
            if !files.is_empty() {
                let what = if files.len() == 1 { "the package file" } else { "the package files" };
                d.message = format!("{} (in {what} {})", d.message.trim_end_matches('.'), files.join(", "));
            }
            d
        })
        .collect();
    diags.sort_by_key(|d| d.severity);
}

fn push(out: &mut Vec<Diagnostic>, severity: Severity, source: String, file: Option<String>, line: Option<u32>, message: String) {
    // A message without words helps nobody (and shows as an empty row).
    if message.trim().is_empty() {
        return;
    }
    let file = file.map(|f| normalize_file(&f));
    let hint = hint_for(&message);
    let d = Diagnostic { severity, source, file, line, column: None, end_line: None, end_column: None, message, hint, fixes: vec![] };
    if !out.contains(&d) {
        out.push(d);
    }
}

/// Errors first; the same message repeated with only numbers changed
/// ("Object @figure.12 already defined" ×33) becomes one entry.
fn finish(out: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut grouped: Vec<(Diagnostic, usize)> = Vec::new();
    for mut d in out.into_iter().filter(|d| !d.message.trim().is_empty()) {
        place_generated(&mut d);
        let key = |x: &Diagnostic| (x.severity, x.source.clone(), x.file.is_none(), group_key(&x.message));
        match grouped.iter_mut().find(|(g, _)| d.file.is_none() && key(g) == key(&d)) {
            Some((_, n)) => *n += 1,
            None => grouped.push((d, 1)),
        }
    }
    let mut out: Vec<Diagnostic> = grouped
        .into_iter()
        .map(|(mut d, n)| {
            if n > 1 {
                d.message = format!("{} (and {} more like it)", d.message, n - 1);
            }
            d
        })
        .collect();
    out.sort_by_key(|d| d.severity);
    out
}

/// A file LaTeX writes itself (table of contents, list of figures …).
fn is_generated_list(file: &str) -> bool {
    let lower = file.to_lowercase();
    [".toc", ".lof", ".lot", ".aux"].iter().any(|e| lower.ends_with(e))
}

/// Such a file is in the build folder, and its line numbers say nothing about
/// the source: name it in the message instead of pointing at a source line.
fn place_generated(d: &mut Diagnostic) {
    let Some(file) = d.file.take_if(|f| is_generated_list(f)) else { return };
    let line = d.line.take().map_or(String::new(), |l| format!(", line {l}"));
    d.message = format!("{} (in the generated file {file}{line})", d.message.trim_end_matches('.'));
    d.hint.get_or_insert_with(|| {
        "LaTeX generates this file from your headings, captions and labels. Look for the one that causes the problem.".to_string()
    });
}

/// After an error TeX stops early, so BibTeX and the later passes never run and
/// references and citations that are fine look undefined. Keeps them as notes
/// that say so. Call once all diagnostics of a build are collected.
pub fn mark_follow_ups(diags: &mut [Diagnostic]) {
    if !diags.iter().any(|d| d.severity == Severity::Error) {
        return;
    }
    for d in diags.iter_mut() {
        let m = &d.message;
        let unresolved = ["Reference `", "Citation ", "LaTeX Warning: Reference `", "LaTeX Warning: Citation ", "There were undefined "];
        if d.severity == Severity::Warning && unresolved.iter().any(|p| m.starts_with(p)) && m.contains("undefined") {
            d.severity = Severity::Info;
            let follow_up = "Probably only a follow-up: the build stopped at an error before references and citations were resolved. Fix the errors and compile again.";
            // Keep the usual advice: it may be a real typo after all.
            d.hint = Some(match d.hint.take() {
                Some(h) => format!("{follow_up} If it stays: {h}"),
                None => follow_up.to_string(),
            });
        }
    }
    diags.sort_by_key(|d| d.severity);
}

/// What repeated messages are grouped by: the message without numbers, and for
/// hyperref's `Object @page.ii already defined` without the whole name, since
/// page labels are also roman numerals.
fn group_key(msg: &str) -> String {
    if let Some(rest) = msg.strip_prefix("Object @") {
        if let Some((name, tail)) = rest.split_once(' ') {
            if tail.starts_with("already defined") {
                let kind = name.split('.').next().unwrap_or(name);
                return format!("Object @{kind} {tail}");
            }
        }
    }
    without_digits(msg)
}

fn without_digits(s: &str) -> String {
    s.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// What the log tells about the build beyond its messages: where TeX was, file
/// by file, when it stopped at each error, and which project files it read.
#[derive(Debug, Clone, Default)]
pub struct LogTrace {
    pub errors: Vec<ErrorSite>,
    /// Project files TeX read, as project-relative paths, in the order it opened them.
    pub project_files: Vec<String>,
}

/// One `! …` error of the log.
#[derive(Debug, Clone)]
pub struct ErrorSite {
    pub message: String,
    /// TeX's `l.N`: the line of the innermost file.
    pub line: Option<u32>,
    /// For `Undefined control sequence`: the command that isn't defined.
    pub undefined: Option<String>,
    /// The files open at the error, outermost first: (name as the log gives it, project file).
    pub chain: Vec<(String, Option<String>)>,
}

impl ErrorSite {
    /// The file TeX was reading, as the log names it.
    pub fn innermost(&self) -> Option<&str> {
        self.chain.last().map(|(raw, _)| raw.as_str())
    }
}

/// Reads [`LogTrace`] from a TeX log (Tectonic's or a classic one).
pub fn trace_log(log: &str, root: Option<&Path>) -> LogTrace {
    let mut trace = LogTrace::default();
    let mut files = FileStack { stack: vec![], root };
    let lines: Vec<&str> = log.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let message = match (line.strip_prefix("! "), split_file_line(line)) {
            (Some(m), _) => Some(m.to_string()),
            (None, Some((_, _, m))) => Some(m.to_string()),
            _ => None,
        };
        if let Some(message) = message {
            let after = &lines[i + 1..lines.len().min(i + 14)];
            let line_no = after.iter().find_map(|l| l.strip_prefix("l.").and_then(|r| r.split_whitespace().next()?.parse().ok()));
            let message = message.trim_end_matches('.').to_string();
            let undefined =
                if message.starts_with("Undefined control sequence") { after.first().and_then(|l| last_command(l)) } else { None };
            let chain = files.stack.iter().map(|f| (f.raw.clone(), f.project.as_deref().map(normalize_file))).collect();
            trace.errors.push(ErrorSite { message, line: line_no, undefined, chain });
            continue;
        }
        let before = files.stack.len();
        files.scan(line);
        for f in files.stack.iter().skip(before) {
            if let Some(p) = &f.project {
                let p = normalize_file(p);
                if !trace.project_files.contains(&p) {
                    trace.project_files.push(p);
                }
            }
        }
    }
    trace
}

/// TeX shows an undefined command as the last token of the first context line:
/// `\macro@name ->\pdfobj ` or `l.12 \foo`.
fn last_command(line: &str) -> Option<String> {
    let t = line.trim_end();
    let at = t.rfind('\\')?;
    let name = &t[at..];
    let ok = name.len() > 1 && (name[1..].chars().all(|c| c.is_ascii_alphabetic() || c == '@') || name.chars().count() == 2);
    ok.then(|| name.to_string())
}

/// Tectonic's console misses most TeX warnings (undefined references and
/// citations, "Please rerun", package warnings) and the source snippet of
/// errors; its `.log` of the final pass has them. Adds the log's warnings that
/// the console didn't report and enriches console errors with the snippet.
pub fn merge_tex_log(diags: &mut Vec<Diagnostic>, tex_log: &str, root: Option<&Path>) {
    let key = |d: &Diagnostic| {
        // The log's box warnings are cut before "in paragraph at lines …".
        let said = d.message.split(" in paragraph").next().unwrap_or_default();
        let said = said.split(" in alignment").next().unwrap_or_default().split(" detected at").next().unwrap_or_default();
        let said = said.split(" (in the generated file").next().unwrap_or_default();
        let m: String = said.to_lowercase().chars().filter(|c| c.is_alphanumeric()).take(30).collect();
        // Tectonic's console names the last line of a box's paragraph, the log
        // parser the first: compare the start of "at lines 9--10" when there is one.
        // A generated file's line is in the message (see `place_generated`).
        let line = if d.message.contains(" (in the generated file") { None } else { box_start_line(&d.message).or(d.line) };
        (line, m)
    };
    for w in parse_tex_log_in(tex_log, root) {
        if w.severity == Severity::Error {
            continue; // the console reports every error already
        }
        if !diags.iter().any(|d| key(d) == key(&w)) {
            diags.push(w);
        }
    }
    let lines: Vec<&str> = tex_log.lines().collect();
    for d in diags.iter_mut().filter(|d| d.severity == Severity::Error && !d.message.contains(" — near ")) {
        let Some(ln) = d.line else { continue };
        let head: String = d.message.trim_end_matches('.').chars().take(25).collect();
        let Some(at) = lines.iter().position(|l| l.strip_prefix("! ").is_some_and(|m| m.starts_with(&head))) else { continue };
        let prefix = format!("l.{ln} ");
        if let Some(ctx) = lines[at + 1..].iter().take(12).find(|l| l.starts_with(&prefix)) {
            let snippet = ctx[prefix.len()..].trim();
            if !snippet.is_empty() && d.message.len() < 120 {
                d.message = format!("{} — near “{snippet}”", d.message.trim_end_matches('.'));
                d.hint = hint_for(&d.message).or(d.hint.take());
            }
        }
    }
    let sorted = finish(std::mem::take(diags));
    *diags = sorted;
}

/// `Underfull \hbox (badness 2671) in paragraph at lines 9--10` → 9.
fn box_start_line(msg: &str) -> Option<u32> {
    if !(msg.starts_with("Overfull \\") || msg.starts_with("Underfull \\")) {
        return None;
    }
    msg.split(" at lines ").nth(1)?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

fn normalize_file(f: &str) -> String {
    let f = f.replace('\\', "/");
    let f = f.trim_start_matches("./");
    if is_bare_input_path(f, true) {
        format!("{f}.tex")
    } else {
        f.to_string()
    }
}

/// `path/file.tex:12: message` → (file, 12, message). Paths may contain `:`
/// on Windows (`C:/x.tex:3: ...`), so search for the `:<digits>: ` pattern.
fn split_file_line(s: &str) -> Option<(String, u32, &str)> {
    split_path_line(s, false)
}

/// [`split_file_line`] for Tectonic's console, where the text after `error: ` /
/// `warning: ` starts with the path: there an included file may also have spaces
/// and no extension (`chapters/my intro:4: …`). Not safe for log lines, which
/// quote the document's text.
fn split_console_line(s: &str) -> Option<(String, u32, &str)> {
    split_path_line(s, true)
}

fn split_path_line(s: &str, spaces: bool) -> Option<(String, u32, &str)> {
    let bytes = s.as_bytes();
    let mut start = 0;
    while let Some(pos) = s[start..].find(':') {
        let colon = start + pos;
        let digits_end = bytes[colon + 1..].iter().position(|b| !b.is_ascii_digit()).map(|p| colon + 1 + p)?;
        if digits_end > colon + 1 && bytes.get(digits_end) == Some(&b':') && bytes.get(digits_end + 1) == Some(&b' ') {
            let file = &s[..colon];
            if file.is_empty() || !(looks_like_tex_path(file) || spaces && is_bare_input_path(file, true)) {
                return None;
            }
            let ln = s[colon + 1..digits_end].parse().ok()?;
            return Some((file.to_string(), ln, s[digits_end + 2..].trim()));
        }
        start = colon + 1;
    }
    None
}

fn looks_like_tex_path(file: &str) -> bool {
    let lower = file.to_lowercase();
    [".tex", ".sty", ".cls", ".bib", ".ltx", ".dtx", ".bbl", ".def", ".cfg", ".clo", ".fd"].iter().any(|e| lower.ends_with(e))
        || is_generated_list(file)
        || is_bare_input_path(file, false)
}

/// `\input{chapters/intro}` makes TeX report `chapters/intro:4: …`, without
/// `.tex`. Accept such paths only when they look like a file path (letters,
/// digits, `_ - . /`, and spaces if `spaces`) and the last part has no extension.
fn is_bare_input_path(file: &str, spaces: bool) -> bool {
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    !name.is_empty()
        && !name.contains('.')
        && file.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\') || spaces && c == ' ')
        && !file.starts_with(['-', ' '])
        && !file.ends_with(' ')
}

/// `my intro.tex`: the last part ends in a short extension of letters and digits.
fn has_extension(file: &str) -> bool {
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    name.rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && (1..=8).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()))
}

fn warning_start(line: &str) -> Option<(String, &str)> {
    if let Some(m) = line.strip_prefix("LaTeX Warning: ") {
        return Some(("LaTeX".into(), m));
    }
    if let Some(m) = line.strip_prefix("LaTeX Font Warning: ") {
        return Some(("LaTeX Font".into(), m));
    }
    for prefix in ["Package ", "Class "] {
        if let Some(rest) = line.strip_prefix(prefix) {
            if let Some((name, msg)) = rest.split_once(" Warning: ") {
                if !name.contains(' ') {
                    return Some((name.to_string(), msg));
                }
            }
        }
    }
    None
}

fn extract_input_line(msg: &str) -> Option<u32> {
    let idx = msg.rfind("input line ")?;
    msg[idx + 11..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

fn strip_input_line(msg: &str) -> String {
    match msg.rfind(" on input line ") {
        Some(idx) => msg[..idx].to_string(),
        None => msg.trim_end_matches('.').to_string(),
    }
}

fn source_for(msg: &str, default: &str) -> String {
    // `Package foo Error: ...` / `Class foo Error: ...`
    for prefix in ["Package ", "Class "] {
        if let Some(rest) = msg.strip_prefix(prefix) {
            if let Some((name, _)) = rest.split_once(" Error") {
                if !name.contains(' ') {
                    return name.to_string();
                }
            }
        }
    }
    default.to_string()
}

fn is_tectonic_noise(msg: &str) -> bool {
    msg.starts_with("halted on potentially-recoverable error")
        || msg.starts_with("the TeX engine had an error")
        || msg.starts_with("failed to run ")
        || msg.starts_with("an error occurred while processing")
        // Only points at the log, whose warnings KernTeX reads anyway.
        || msg.starts_with("warnings were issued by the TeX engine")
}

/// xdvipdfmx about a Type 1 font it converts (`Obsolete four arguments of "endchar" …`).
fn is_font_embedding_note(msg: &str) -> bool {
    msg.starts_with("Obsolete four arguments of \"endchar\"")
}

/// biblatex's note that it runs BibTeX, not Biber ("fall-back BibTeX(8) backend").
fn is_bibtex_fallback(msg: &str) -> bool {
    msg.to_lowercase().contains("fall-back bibtex")
}

/// Follow-up messages that only repeat that TeX gave up after a real error.
fn is_tex_noise(msg: &str) -> bool {
    let m = msg.trim_start();
    m.starts_with("Emergency stop") || m.starts_with("==> Fatal error") || m.starts_with("*** (job aborted")
}

fn is_network_error(m: &str) -> bool {
    let l = m.to_lowercase();
    [
        "error sending request",
        "failed to lookup address",
        "dns error",
        "connection refused",
        "network is unreachable",
        "timed out",
        "tcp connect error",
        "could not resolve host",
    ]
    .iter()
    .any(|k| l.contains(k))
}

/// Plain-language help for common Typst messages that come without a hint.
pub fn typst_hint(msg: &str) -> Option<String> {
    let m = msg.to_lowercase();
    let h = if m.starts_with("unknown variable") {
        "This name isn't defined. Check the spelling, define it with #let, or import it (e.g. #import \"@preview/…\": name)."
    } else if m.starts_with("expected") {
        "Typst expected something else here — often a missing closing bracket, parenthesis or quote just before this spot."
    } else if m.contains("unclosed delimiter") {
        "A bracket, parenthesis or brace is opened but never closed. Add the closing counterpart."
    } else if m.contains("file not found") {
        "The file doesn't exist at this path. Paths are relative to the file that uses them; check the name and folder."
    } else if m.contains("package not found") || m.contains("failed to download package") {
        "Typst couldn't get this package. Check the name and version on typst.app/universe, and that you're online — packages are downloaded once and then cached."
    } else if m.contains("label") && m.contains("does not exist") {
        "No element has this label. Add <label> after the heading or figure you want to reference, or fix the spelling."
    } else if m.contains("unknown font family") {
        "This font isn't installed. Install it, or pick another font in #set text(font: \"…\")."
    } else {
        return None;
    };
    Some(h.to_string())
}

const VARIABLE_FONT: &str = "The usual cause is a variable font — one file with all weights, like Roboto on newer Android versions or many Google Fonts — which XeTeX can't embed. Use a font with separate files per weight instead (e.g. \\setmainfont{Noto Serif}, or put a static font's .ttf/.otf files into the project and load them with \\setmainfont{name.ttf}[Path=./]).";

/// What to tell the user when the engine died from a signal instead of reporting an error.
/// `console` is its output up to then: the last program Tectonic started tells where it happened.
pub fn crash_hint(console: &str) -> String {
    let last = console.lines().rev().find(|l| l.trim_start().starts_with("note: Running "));
    if last.is_some_and(|l| l.contains("xdvipdfmx")) {
        // Seen on Android: xdvipdfmx sometimes crashes on a variable font instead of rejecting it.
        format!("The engine crashed while writing the PDF (xdvipdfmx). {VARIABLE_FONT}")
    } else {
        "The engine ended unexpectedly instead of reporting an error. Try again; if it keeps happening, open “Raw log” at the bottom of the Problems panel to see how far it got.".to_string()
    }
}

/// Plain-language explanations for the most common problems.
pub fn hint_for(msg: &str) -> Option<String> {
    let m = msg;
    let quoted = || -> Option<String> {
        // Text between `…' or "…"
        let start = m.find('`').or_else(|| m.find('"')).map(|i| i + 1)?;
        let end = m[start..].find(['\'', '"']).map(|e| start + e)?;
        Some(m[start..end].to_string())
    }()
    .unwrap_or_default();

    let hint = if m.starts_with(BLOCKED) && m.contains(" read ") {
        "KernTeX runs the TeX engine in a sandbox that can only read the project, TeX's packages and system fonts, so documents can't reach your other files. Copy the file into the project and use a relative path such as images/logo.png.".to_string()
    } else if m.starts_with(BLOCKED) {
        "KernTeX runs the TeX engine in a sandbox that can only write into the build folder. Use a plain file name in \\openout (e.g. notes.txt, without ../ or C:/); it ends up in .kerntex/out.".to_string()
    } else if m.contains("pygmentize") || m.contains("Pygments") && m.contains("installed") {
        "minted runs Pygments, a Python program, to colour code, and it isn't installed (or not on your PATH). Install Python, then run “pip install Pygments” in a terminal, restart KernTeX and compile again.".to_string()
    } else if m.starts_with(SHELL_ESCAPE_REFUSED) {
        SHELL_ESCAPE_HINT.to_string()
    } else if m.contains("Invalid font") {
        format!("The PDF writer (xdvipdfmx) couldn't embed a font. {VARIABLE_FONT}")
    } else if m.contains("Undefined control sequence") {
        "This command isn't defined. Check its spelling, or load the package that provides it with \\usepackage{…} in the preamble."
            .to_string()
    } else if m.contains("Missing $ inserted") {
        "Math-only content (e.g. ^, _ or \\alpha) appears outside math mode. Wrap it in $…$, or write the character literally as \\_ or \\^{}.".to_string()
    } else if (m.contains("File `") || m.contains("file `")) && m.contains("not found") || m.contains("I can't find file") {
        let name = if quoted.is_empty() { "the file".to_string() } else { format!("“{quoted}”") };
        format!("LaTeX can't find {name}. If it's a package, check the name — Tectonic downloads packages automatically, with latexmk install it via your TeX distribution (tlmgr / MiKTeX Console). If it's one of your files, check the path relative to the main file.")
    } else if m.contains("Missing \\begin{document}") {
        "Something is typeset in the preamble (before \\begin{document}). Move the text below \\begin{document}, or look for a stray character.".to_string()
    } else if m.contains("Environment") && m.contains("undefined") {
        "This environment doesn't exist. Check the spelling in \\begin{…}, or load the package that defines it.".to_string()
    } else if m.contains("ended by \\end{") || m.contains("\\begin{document} ended by") {
        "\\begin and \\end don't match. Every \\begin{x} must be closed by \\end{x}, and nested environments must close in reverse order."
            .to_string()
    } else if m.contains("Runaway argument") || m.contains("Paragraph ended before") || m.contains("File ended while scanning") {
        "An opening brace { (or bracket) is never closed. Look just before the reported line for a missing }.".to_string()
    } else if m.contains("Too many }'s") || m.contains("Extra }") {
        "There's a closing brace } without a matching {. Remove it or add the missing opening brace.".to_string()
    } else if m.contains("Extra alignment tab") {
        "A table row has more & separators than the column specification allows. Add a column to \\begin{tabular}{…} or remove an &."
            .to_string()
    } else if m.contains("Misplaced alignment tab") {
        "& is only allowed inside tables and alignments. Write \\& for a literal ampersand.".to_string()
    } else if m.contains("Citation") && m.contains("undefined") {
        "No bibliography entry has this key. Check the key in your .bib file and that the bibliography is included (\\bibliography{…} or \\addbibresource{…}).".to_string()
    } else if m.contains("Reference") && m.contains("undefined") {
        "No matching \\label{…} was found. Check the spelling — references also stay unresolved until the next compile pass.".to_string()
    } else if m.contains("multiply defined") || m.contains("multiply-defined") {
        "The same \\label is used more than once. Give every label a unique name.".to_string()
    } else if m.starts_with("Overfull \\hbox") {
        "A line sticks out into the margin. Rephrase it, allow hyphenation (e.g. long URLs with \\url{…}), or load \\usepackage{microtype}."
            .to_string()
    } else if m.starts_with("Underfull") {
        "A line or page is stretched more than LaTeX likes. Usually harmless; often caused by \\\\ or \\newline at the end of a paragraph."
            .to_string()
    } else if m.contains("not set up for use with LaTeX") {
        // Only pdfLaTeX says this; XeTeX (Tectonic) and LuaTeX read Unicode.
        "A special Unicode character can't be typeset with pdfLaTeX. Replace it with a LaTeX command, or switch the engine to XeLaTeX/LuaLaTeX (Tectonic supports Unicode natively).".to_string()
    } else if m.contains("Invalid UTF-8") {
        "The file isn't saved as UTF-8 (often it's Latin-1 or Windows-1252), so TeX replaced a character it couldn't read. Save the file as UTF-8 and compile again.".to_string()
    } else if m.contains("Font") && m.contains("not found") || m.contains("The font") && m.contains("cannot be found") {
        "This font isn't installed. Install it on your system or pick another font in \\setmainfont{…}.".to_string()
    } else if m.contains("biber") && m.contains("program not found") {
        "Biber isn't installed — biblatex is set to use it (backend=biber, the default), but Tectonic doesn't include it. Either install Biber (it comes with TeX Live and MiKTeX), or load biblatex with backend=bibtex, which works out of the box.".to_string()
    } else if m.contains("program not found") {
        "A helper program the document needs isn't installed or isn't on your PATH. Install it, or change the document so it isn't needed."
            .to_string()
    } else if m.starts_with("Object @") && m.contains("already defined") {
        "Usually harmless: hyperref created the same internal link target twice, often because figure or table numbers restart (e.g. per chapter or in the appendix). If links jump to the wrong place, add \\hypersetup{hypertexnames=false} after loading hyperref.".to_string()
    } else if m.contains("ignored with utf8 based engines") {
        "Harmless: XeTeX and LuaTeX (and so Tectonic) read UTF-8 by themselves, so this package has nothing to do. You can remove the line that loads it.".to_string()
    } else if m.contains("Font expansion does not work with xetex") {
        "Tectonic is based on XeTeX, which can't do microtype's font expansion. Load it as \\usepackage[expansion=false]{microtype} (protrusion still works), or switch the engine to latexmk with pdfLaTeX in Settings if TeX Live or MiKTeX is installed.".to_string()
    } else if m.contains("Option clash") {
        "The same package is loaded twice with different options. Load it once with all options, or use \\PassOptionsToPackage{…}{…} before \\documentclass.".to_string()
    } else if m.contains("Can be used only in preamble") {
        "This command must be placed before \\begin{document}.".to_string()
    } else if m.contains("There's no line here to end") {
        "\\\\ or \\newline is used where there is no line, e.g. right after a paragraph break. Remove it, or use \\vspace{…} for extra space.".to_string()
    } else if m.contains("Float(s) lost") || m.contains("Not in outer par mode") {
        "A figure or table is placed somewhere floats aren't allowed (e.g. inside a minipage or another float). Move it out, or use [H] from the float package.".to_string()
    } else if is_bibtex_fallback(m) {
        "biblatex uses BibTeX instead of Biber here. That's fine for most documents (and what the built-in Tectonic engine supports); install Biber and remove `backend=bibtex` if you need Biber-only features.".to_string()
    } else if m.contains("Label(s) may have changed") || m.contains("Rerun") {
        "Cross-references changed. KernTeX re-runs automatically; if it persists, compile once more.".to_string()
    } else if m.contains("I didn't find a database entry") {
        let key = if quoted.is_empty() { String::new() } else { format!(" for “{quoted}”") };
        format!("Your .bib file has no entry{key}. Check the citation key and that the right .bib file is referenced.")
    } else if m.contains("I couldn't open database file") || m.contains("Cannot find") && m.contains(".bib") {
        "The .bib file couldn't be found. Check the name in \\bibliography{…} / \\addbibresource{…} (path relative to the main file)."
            .to_string()
    } else if is_network_error(m) {
        "Tectonic needs an internet connection to download TeX packages — always on the first compile, and later whenever a document uses a package it hasn't downloaded yet. Connect to the internet and compile again; afterwards it works offline.".to_string()
    } else if m.contains("Missing number") {
        "LaTeX expected a number or length here (e.g. 2cm or 0.5\\textwidth). Check the arguments near the reported line.".to_string()
    } else if m.contains("Illegal unit of measure") {
        "A length is missing its unit. Write e.g. 2cm, 10pt or 0.5\\linewidth instead of a bare number.".to_string()
    } else {
        return None;
    };
    Some(hint)
}

/// Heuristic tracking of which file TeX is currently reading, from the
/// `(./chapter.tex ... )` nesting in the log. Good enough to attribute
/// warnings that only say "on input line N".
struct FileStack<'a> {
    stack: Vec<Frame>,
    /// Project folder, to recognise files named without `./`.
    root: Option<&'a Path>,
}

/// A file TeX has open: the name the log gives, and the project file it is, if one.
#[derive(Debug, Clone)]
struct Frame {
    raw: String,
    project: Option<String>,
}

impl FileStack<'_> {
    fn current(&self) -> Option<String> {
        self.stack.iter().rev().find_map(|f| f.project.clone())
    }

    /// Whether the file TeX is reading is one of the project's (or nothing is known).
    fn innermost_is_project(&self) -> bool {
        self.stack.last().is_none_or(|f| f.project.is_some())
    }

    /// The project file `name` stands for, if it is one.
    fn user_file(&self, name: &str) -> Option<String> {
        if (name.starts_with("./") || name.starts_with(".\\")) && looks_like_tex_path(name) {
            return Some(name.to_string());
        }
        let root = self.root?;
        if name.is_empty() || Path::new(name).is_absolute() || name.starts_with("..") {
            return None;
        }
        if root.join(name).is_file() {
            return Some(name.to_string());
        }
        // `(chapters/intro` for chapters/intro.tex; `normalize_file` adds the extension.
        // LaTeX's own lists live in the build folder; `finish` words them.
        if is_generated_list(name) {
            return Some(name.to_string());
        }
        (is_bare_input_path(name, true) && root.join(format!("{name}.tex")).is_file()).then(|| name.to_string())
    }

    /// The log writes names with spaces unquoted (`(chapters/my intro`): the
    /// longest run of words after `(` that is a file in the project.
    fn spaced_file(&self, after: &str) -> Option<String> {
        let root = self.root?;
        let text = after.split(['(', ')']).next().unwrap_or_default().trim_end();
        let ends: Vec<usize> = text.match_indices(' ').map(|(i, _)| i).chain([text.len()]).take(8).collect();
        // A single word is `user_file`'s business.
        ends.iter().skip(1).rev().map(|&end| &text[..end]).find_map(|name| {
            if Path::new(name).is_absolute() || name.starts_with("..") {
                return None;
            }
            // Ask the file system only about names that look like files: `(283.9pt too wide)`
            // and other text in parentheses come up for every '(' in the log.
            let exists = if is_bare_input_path(name, true) {
                root.join(format!("{name}.tex")).is_file()
            } else {
                has_extension(name) && root.join(name).is_file()
            };
            exists.then(|| name.to_string())
        })
    }

    fn scan(&mut self, line: &str) {
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '(' => {
                    let after: String = chars[i + 1..].iter().take_while(|c| **c != '(' && **c != ')').collect();
                    if let Some(name) = self.spaced_file(&after) {
                        i += 1 + name.chars().count();
                        self.stack.push(Frame { raw: name.clone(), project: Some(name) });
                        continue;
                    }
                    let rest: String = chars[i + 1..].iter().take_while(|c| !c.is_whitespace() && **c != '(' && **c != ')').collect();
                    let project = self.user_file(&rest);
                    self.stack.push(Frame { raw: rest.clone(), project });
                    i += 1 + rest.chars().count();
                    continue;
                }
                ')' => {
                    self.stack.pop();
                }
                _ => {}
            }
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_refusals_in_plain_words() {
        // Real Tectonic 0.17 output inside the sandbox (Windows, German).
        let out = "warning: open of input C:/Users/n/secret.txt failed\n\
            caused by: Zugriff verweigert (os error 5)\n\
            note: Writing `C:\\p\\.kerntex\\out\\main.aux` (32 B)\n\
            note: Writing `C:\\p\\.kerntex\\out\\../../../escaped.txt` (2 B)\n\
            error: Eine Datei kann nicht erstellt werden, wenn sie bereits vorhanden ist. (os error 183)\n";
        let d = parse_tectonic(out);
        assert_eq!(d.len(), 2, "{d:#?}");
        assert!(d.iter().all(|d| d.severity == Severity::Error && d.hint.as_deref().is_some_and(|h| h.contains("sandbox"))));
        assert!(d.iter().any(|d| d.message == format!("{BLOCKED} read “C:/Users/n/secret.txt”, which is outside the project")), "{d:#?}");
        assert!(
            d.iter().any(|d| d.message == format!("{BLOCKED} write “../../../escaped.txt”, which is outside the build folder")),
            "{d:#?}"
        );
        // An ordinary missing input is not a sandbox refusal.
        assert!(parse_tectonic("warning: open of input x.png failed\ncaused by: not found (os error 2)\n")
            .iter()
            .all(|d| !d.message.starts_with(BLOCKED)));
    }

    #[test]
    fn tectonic_log_warnings_get_their_files() {
        let root = std::env::temp_dir().join(format!("kerntex-diag-{}", std::process::id()));
        std::fs::create_dir_all(root.join("kapitel/test")).unwrap();
        std::fs::write(root.join("ok.tex"), "").unwrap();
        std::fs::write(root.join("kapitel/test/warn.tex"), "").unwrap();
        // Shape of a real Tectonic log: no `./`, included files without extension.
        let log = "(ok.tex\n(size10.clo)\n\
            LaTeX Warning: Reference `sec:nichtda' on page 1 undefined on input line 5.\n\n\
            (kapitel/test/warn\n\n\
            LaTeX Warning: Reference `other:missing' on page 1 undefined on input line 1.\n\n\
            ) [1\n\n] (ok.aux)\n )\n";
        let d = parse_tex_log_in(log, Some(&root));
        let at = |m: &str| d.iter().find(|x| x.message.contains(m)).map(|x| (x.file.clone(), x.line));
        assert_eq!(at("sec:nichtda"), Some((Some("ok.tex".into()), Some(5))), "{d:#?}");
        assert_eq!(at("other:missing"), Some((Some("kapitel/test/warn.tex".into()), Some(1))), "{d:#?}");
        // Without the project folder, the bundle's files can't be told from the project's.
        assert!(parse_tex_log(log).iter().all(|x| x.file.is_none()));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn error_in_input_file_without_extension() {
        let d = parse_tectonic("error: kapitel/test/mcp_test:4: Undefined control sequence\n");
        assert_eq!((d[0].file.as_deref(), d[0].line), (Some("kapitel/test/mcp_test.tex"), Some(4)));
        let d = parse_tectonic("error: kapitel/Größen:2: Undefined control sequence\n");
        assert_eq!(d[0].file.as_deref(), Some("kapitel/Größen.tex"));
        // Not every `word:12:` is a file.
        assert!(parse_tectonic("error: something bad: 12 things\n")[0].file.is_none());
    }

    #[test]
    fn spaces_in_included_file_names() {
        // Real Tectonic 0.17 output and log for `\input{chapters/mit space}`.
        let d = parse_tectonic("error: chapters/mit space:2: Undefined control sequence\n");
        assert_eq!((d[0].file.as_deref(), d[0].line), (Some("chapters/mit space.tex"), Some(2)));
        let root = std::env::temp_dir().join(format!("kerntex-diag-space-{}", std::process::id()));
        std::fs::create_dir_all(root.join("chapters")).unwrap();
        std::fs::write(root.join("chapters/mit space.tex"), "").unwrap();
        let log = "(main.tex\n(chapters/mit space\nLaTeX Warning: Reference `x' on page 1 undefined on input line 1.\n\n))";
        let d = parse_tex_log_in(log, Some(&root));
        assert_eq!(d[0].file.as_deref(), Some("chapters/mit space.tex"), "{d:#?}");
        // Text in parentheses next to a spaced file name is not one.
        let log = "(main.tex\n(chapters/mit space\nOverfull \\hbox (283.9pt too wide) in paragraph at lines 3--3\n))";
        let d = parse_tex_log_in(log, Some(&root));
        assert_eq!((d[0].file.as_deref(), d[0].line), (Some("chapters/mit space.tex"), Some(3)), "{d:#?}");
        assert!(!has_extension("283.9pt too wide") && !has_extension("283.9pt too") && has_extension("chapters/my intro.tex"));
        std::fs::remove_dir_all(&root).ok();
        // Quoted document text in a log is not a file.
        assert!(parse_tex_log("\\TU/lmr/m/n/10 John 3:16: For\n").is_empty());
    }

    #[test]
    fn generated_files_are_not_blamed_on_the_source() {
        let root = std::env::temp_dir();
        let mut d = parse_tectonic("warning: toc.toc:2: Overfull \\hbox (283.9pt too wide) in paragraph at lines 2--2\n");
        let log = "(toc.tex\n (toc.toc\n\nLaTeX Warning: Reference `nope' on page 1 undefined on input line 2.\n\n) )";
        merge_tex_log(&mut d, log, Some(&root));
        assert_eq!(d.len(), 2, "{d:#?}");
        // The same box from console and log is one entry.
        merge_tex_log(&mut d, "(toc.tex\n (toc.toc\nOverfull \\hbox (283.9pt too wide) in paragraph at lines 2--2\n) )", Some(&root));
        assert_eq!(d.len(), 2, "{d:#?}");
        for x in &d {
            assert_eq!((x.file.as_deref(), x.line), (None, None), "{x:?}");
            assert!(x.message.ends_with("(in the generated file toc.toc, line 2)"), "{}", x.message);
        }
    }

    #[test]
    fn undefined_references_after_an_error_are_notes() {
        let log = "(main.tex\nLaTeX Warning: Reference `sec:intro' on page 1 undefined on input line 5.\n\nLaTeX Warning: Citation `knuth84' on page 1 undefined on input line 5.\n\n)";
        let mut ok = Vec::new();
        merge_tex_log(&mut ok, log, None);
        mark_follow_ups(&mut ok);
        assert!(ok.iter().all(|d| d.severity == Severity::Warning), "{ok:#?}");

        let mut d = parse_tectonic("error: main.tex:7: Undefined control sequence\n");
        merge_tex_log(&mut d, log, None);
        mark_follow_ups(&mut d);
        assert_eq!((d.len(), d[0].severity), (3, Severity::Error));
        assert!(d[1..].iter().all(|d| d.severity == Severity::Info && d.hint.as_deref().unwrap().contains("follow-up")), "{d:#?}");
        // The usual advice stays, in case it is a real typo.
        assert!(d[1..].iter().all(|d| d.hint.as_deref().unwrap().contains("If it stays: No ")), "{d:#?}");
    }

    #[test]
    fn missing_biber_is_named() {
        let out = "note: Running TeX ...\nnote: Running biber ...\nerror: program not found\n";
        let d = parse_tectonic(out);
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].source, "Biber");
        assert!(d[0].message.contains("biber"));
        assert!(d[0].hint.as_deref().unwrap().contains("backend=bibtex"));
    }

    #[test]
    fn repeated_warnings_are_grouped() {
        let out: String = (1..=33).map(|n| format!("warning: Object @figure.{n} already defined.\n")).collect();
        let d = parse_tectonic(&out);
        assert_eq!(d.len(), 1);
        assert!(d[0].message.ends_with("(and 32 more like it)"), "{}", d[0].message);
        assert!(d[0].hint.as_deref().unwrap().contains("hypertexnames=false"));
    }

    #[test]
    fn tectonic_log_adds_warnings_and_snippets() {
        let console = "note: Running TeX ...\nerror: kapitel/a:4: Undefined control sequence\n";
        let log = "(main.tex (kapitel/a.tex\n! Undefined control sequence.\nl.4 Text \\foo\n                bar\n)\nLaTeX Warning: Reference `sec:nichtda' on page 1 undefined on input line 9.\n\nLaTeX Warning: Citation `gibtsnicht2099' on page 1 undefined on input line 10.\n\nLaTeX Warning: There were undefined references.\n)";
        let mut d = parse_tectonic(console);
        merge_tex_log(&mut d, log, None);
        assert_eq!(d[0].severity, Severity::Error);
        assert!(d[0].message.contains("near “Text \\foo”"), "{}", d[0].message);
        let msgs: Vec<&str> = d.iter().map(|d| d.message.as_str()).collect();
        assert!(msgs.iter().any(|m| m.contains("sec:nichtda")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("gibtsnicht2099")), "{msgs:?}");
        // Merging again adds nothing twice.
        let n = d.len();
        merge_tex_log(&mut d, log, None);
        assert_eq!(d.len(), n);
    }

    /// Real first compile of a KOMA-Script thesis on Windows (Tectonic 0.15,
    /// empty cache; only the user's path was anonymized).
    #[test]
    fn tectonic_first_run_windows() {
        let out = include_str!("testdata/tectonic-first-run-windows.txt");
        let d = parse_tectonic(out);
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!((d[0].file.as_deref(), d[0].line), (Some("thesis.tex"), Some(77)));
        assert!(d[0].hint.as_deref().unwrap().contains("expansion=false"));
        // Without a located error, the generic message stays so something is shown.
        let bare = parse_tectonic("error: something bad happened inside XeTeX; its output follows:\n");
        assert_eq!(bare.len(), 1);
    }

    /// Real Tectonic 0.17 build of a KIT seminar thesis: KOMA-Script, biblatex
    /// with backend=bibtex and sorting=none, `\include` for the title page,
    /// affidavit and abstract. Console, final log and `.blg` files as written.
    mod include_bibtex {
        pub const CONSOLE: &str = include_str!("testdata/tectonic-include-bibtex/console.txt");
        pub const LOG: &str = include_str!("testdata/tectonic-include-bibtex/thesis.log");
        pub const MAIN_BLG: &str = include_str!("testdata/tectonic-include-bibtex/thesis.blg");
        pub const TITLEPAGE_BLG: &str = include_str!("testdata/tectonic-include-bibtex/titlepage.blg");
        pub const AFFIDAVIT_BLG: &str = include_str!("testdata/tectonic-include-bibtex/affidavit.blg");
    }

    /// The project's own files, for telling them from the bundle's packages.
    fn kit_project(test: &str) -> std::path::PathBuf {
        // One folder per test: tests run in parallel and each removes its own.
        let root = std::env::temp_dir().join(format!("kerntex-diag-kit-{test}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sections")).unwrap();
        for f in ["thesis.tex", "thesisclass.cls", "macros.tex", "titlepage.tex"] {
            std::fs::write(root.join(f), "").unwrap();
        }
        for s in
            ["affidavit", "abstract", "introduction", "methodology", "fundamentals", "main_body", "discussion", "conclusion", "appendix"]
        {
            std::fs::write(root.join(format!("sections/{s}.tex")), "").unwrap();
        }
        root
    }

    /// What compile.rs does with a Tectonic build.
    fn kit_diagnostics(root: &Path) -> Vec<Diagnostic> {
        use include_bibtex::*;
        let mut d = parse_tectonic(CONSOLE);
        merge_tex_log(&mut d, LOG, Some(root));
        let others = [("titlepage".to_string(), TITLEPAGE_BLG.to_string()), ("sections/affidavit".to_string(), AFFIDAVIT_BLG.to_string())];
        apply_bibtex_logs(&mut d, Some(MAIN_BLG), &others);
        mark_foreign_files(&mut d, |f| root.join(f).is_file());
        mark_unconfirmed_reruns(&mut d);
        mark_follow_ups(&mut d);
        d
    }

    #[test]
    fn include_and_bibtex_leave_only_real_warnings() {
        let root = kit_project("warnings");
        let d = kit_diagnostics(&root);
        std::fs::remove_dir_all(&root).ok();
        let warnings: Vec<&str> = d.iter().filter(|x| x.severity == Severity::Warning).map(|x| x.message.as_str()).collect();
        for noise in [
            "errors were issued by BibTeX",
            "warnings were issued by the TeX engine",
            "Invalid UTF-8",
            "Obsolete four arguments",
            "There were undefined",
            "Please (re)run",
        ] {
            assert!(!warnings.iter().any(|m| m.contains(noise)), "{noise}: {warnings:#?}");
        }
        assert!(
            d.iter().all(|x| !x.message.starts_with("errors were issued by BibTeX") && !x.message.starts_with("warnings were issued")),
            "{d:#?}"
        );
        // Each box once, from the console, with its paragraph's lines.
        for lines in ["lines 9--10", "lines 19--20"] {
            let boxes: Vec<_> =
                d.iter().filter(|x| x.file.as_deref() == Some("sections/introduction.tex") && x.message.starts_with("Underfull")).collect();
            assert_eq!(boxes.iter().filter(|x| x.message.contains(lines)).count(), 1, "{boxes:#?}");
        }
        assert_eq!(
            d.iter().filter(|x| x.message.starts_with("Underfull") && x.file.as_deref() == Some("sections/introduction.tex")).count(),
            2,
            "{d:#?}"
        );
        // hyperref's @page.1, .2, .i, .ii are one entry.
        assert_eq!(d.iter().filter(|x| x.message.starts_with("Object @page")).count(), 1, "{d:#?}");
        assert_eq!(warnings.len(), 8, "{warnings:#?}");
    }

    fn warning_in(file: &str, message: &str) -> Diagnostic {
        Diagnostic {
            severity: Severity::Warning,
            source: "LaTeX".into(),
            file: Some(file.into()),
            line: Some(3),
            column: None,
            end_line: None,
            end_column: None,
            message: message.into(),
            hint: None,
            fixes: vec![],
        }
    }

    /// [`mark_foreign_files`] in a project that has only main.tex.
    fn mark_foreign(mut d: Vec<Diagnostic>) -> Vec<Diagnostic> {
        mark_foreign_files(&mut d, |f| f == "main.tex");
        d
    }

    #[test]
    fn package_files_are_notes_with_their_own_hint() {
        let root = kit_project("packages");
        let d = kit_diagnostics(&root);
        std::fs::remove_dir_all(&root).ok();
        // fmtcount.sty, fcprefix.sty and fc-english.def aren't UTF-8: nothing to do about that.
        assert!(!d.iter().any(|x| x.message.contains("Invalid UTF-8")), "{d:#?}");
        // Other notes of package files are kept, with the hint that says where they come from.
        let foreign = mark_foreign(vec![
            warning_in("fmtcount.sty", "Some note"),
            warning_in("fmtcount.sty", "Invalid UTF-8 byte or sequence at line 3 replaced by U+FFFD."),
        ]);
        assert_eq!(foreign.len(), 1, "{foreign:#?}");
        assert_eq!((foreign[0].severity, foreign[0].message.as_str()), (Severity::Info, "Some note (in the package file fmtcount.sty)"));
        assert!(foreign[0].hint.as_deref().unwrap().contains("TeX package"), "{foreign:?}");
        // In a project file the hint is about the file's encoding, not about the engine.
        let own = parse_tectonic("warning: main.tex:3: Invalid UTF-8 byte or sequence at line 3 replaced by U+FFFD.\n");
        assert!(own[0].hint.as_deref().unwrap().contains("UTF-8") && !own[0].hint.as_deref().unwrap().contains("XeLaTeX"));
        assert!(hint_for("Unicode character ä (U+00E4) not set up for use with LaTeX").unwrap().contains("pdfLaTeX"));
    }

    #[test]
    fn bibtex_runs_on_included_aux_files() {
        assert_eq!(bibtex_runs(include_bibtex::CONSOLE), ["thesis", "sections/affidavit", "sections/abstract", "titlepage"]);
        let generic =
            || parse_tectonic("warning: errors were issued by BibTeX, but were ignored; use --print and/or --keep-logs for details.\n");
        // Only the "found no …" of included files: the summary goes.
        let mut d = generic();
        apply_bibtex_logs(&mut d, Some(include_bibtex::MAIN_BLG), &[("titlepage".into(), include_bibtex::TITLEPAGE_BLG.into())]);
        assert!(d.is_empty(), "{d:#?}");
        // The main document without a bibliography is a real problem.
        let mut d = generic();
        let main = include_bibtex::TITLEPAGE_BLG.replace("titlepage", "thesis");
        apply_bibtex_logs(&mut d, Some(&main), &[]);
        assert!(d.iter().all(|x| x.severity == Severity::Error && x.source == "BibTeX"), "{d:#?}");
        assert!(d.iter().any(|x| x.message.starts_with("I found no \\bibdata")), "{d:#?}");
        // Another error in an included file's .blg is named, the summary replaced.
        let mut d = generic();
        let other = "The top-level auxiliary file: a.aux\nI couldn't open style file plain.bst\n(There was 1 error message)\n";
        apply_bibtex_logs(&mut d, Some(include_bibtex::MAIN_BLG), &[("a".into(), other.into())]);
        assert_eq!(d.len(), 1, "{d:#?}");
        assert!(d[0].message.ends_with("(in a.blg)"), "{}", d[0].message);
        // Without the main .blg nothing says it was harmless.
        let mut d = generic();
        apply_bibtex_logs(&mut d, None, &[("titlepage".into(), include_bibtex::TITLEPAGE_BLG.into())]);
        assert_eq!(d.len(), 1);
        // BibTeX's warnings in the main .blg now show with Tectonic too.
        let mut d = Vec::new();
        apply_bibtex_logs(&mut d, Some("Warning--I didn't find a database entry for \"nokey\"\n(There was 1 warning)\n"), &[]);
        assert_eq!((d.len(), d[0].severity), (1, Severity::Warning));
    }

    #[test]
    fn rerun_requests_without_undefined_keys_are_notes() {
        let log = "(main.tex\nLaTeX Warning: There were undefined references.\n\nPackage biblatex Warning: Please (re)run BibTeX on the file(s):\n(biblatex)                main\n(biblatex)                and rerun LaTeX afterwards.\n\n)";
        let mut d = parse_tex_log(log);
        mark_unconfirmed_reruns(&mut d);
        assert_eq!(d.len(), 2, "{d:#?}");
        assert!(d.iter().all(|x| x.severity == Severity::Info && x.hint.as_deref().unwrap().contains("sorting=none")), "{d:#?}");
        // With a concrete undefined citation they stay warnings.
        let log = log.replace(
            "LaTeX Warning: There",
            "LaTeX Warning: Citation `nokey' on page 1 undefined on input line 3.\n\nLaTeX Warning: There",
        );
        let mut d = parse_tex_log(&log);
        mark_unconfirmed_reruns(&mut d);
        assert!(d.iter().all(|x| x.severity == Severity::Warning), "{d:#?}");
    }

    #[test]
    fn font_embedding_note_is_info() {
        let d = parse_tectonic(
            "note: Running xdvipdfmx ...\nwarning: Obsolete four arguments of \"endchar\" will be used for Type 1 \"seac\" operator.\n",
        );
        assert_eq!((d.len(), d[0].severity), (1, Severity::Info));
        assert!(parse_tectonic("warning: warnings were issued by the TeX engine; use --print and/or --keep-logs for details.\n").is_empty());
    }

    #[test]
    fn tectonic_located_error() {
        let out = "note: Running TeX ...\nerror: chapters/intro.tex:12: Undefined control sequence\nerror: halted on potentially-recoverable error as specified\n";
        let d = parse_tectonic(out);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].file.as_deref(), Some("chapters/intro.tex"));
        assert_eq!(d[0].line, Some(12));
        assert!(d[0].hint.as_deref().unwrap().contains("\\usepackage"));
    }

    #[test]
    fn tectonic_keeps_only_final_pass_warnings() {
        // Output shape taken from a real Tectonic run: a box that is overfull only
        // before BibTeX resolves the citations, and one that stays overfull.
        let out = "note: Running TeX ...\n\
            warning: main.tex:139: Overfull \\hbox (32.9pt too wide) in paragraph at lines 135--139\n\
            warning: main.tex:9: Overfull \\hbox (379.5pt too wide) in paragraph at lines 5--9\n\
            note: Running BibTeX on main.aux ...\n\
            note: Rerunning TeX because bibtex was run ...\n\
            warning: main.tex:9: Overfull \\hbox (379.5pt too wide) in paragraph at lines 5--9\n\
            note: Rerunning TeX because \"main.toc\" changed ...\n\
            warning: main.tex:9: Overfull \\hbox (379.07pt too wide) in paragraph at lines 5--9\n\
            note: Running xdvipdfmx ...\n";
        let d = parse_tectonic(out);
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].line, Some(9));
        assert!(d[0].message.contains("379.07pt"));
    }

    #[test]
    fn tectonic_missing_package() {
        let d = parse_tectonic("error: main.tex:3: LaTeX Error: File `foobar.sty' not found.\n");
        assert_eq!(d[0].severity, Severity::Error);
        assert!(d[0].hint.as_deref().unwrap().contains("“foobar.sty”"));
    }

    #[test]
    fn tex_log_error_with_context() {
        let log = "(./main.tex\n./main.tex:7: Undefined control sequence.\nl.7 \\foo\n         bar\n)";
        let d = parse_tex_log(log);
        assert_eq!(d[0].line, Some(7));
        assert_eq!(d[0].file.as_deref(), Some("main.tex"));
        assert!(d[0].message.contains("\\foo"));
    }

    #[test]
    fn tex_log_warning_in_included_file() {
        let log = "(./main.tex (./chapters/a.tex\nLaTeX Warning: Reference `fig:x' on page 1 undefined on input line 4.\n)\n";
        let d = parse_tex_log(log);
        assert_eq!(d[0].severity, Severity::Warning);
        assert_eq!(d[0].file.as_deref(), Some("chapters/a.tex"));
        assert_eq!(d[0].line, Some(4));
        assert_eq!(d[0].message, "Reference `fig:x' on page 1 undefined");
    }

    #[test]
    fn package_warning_continuation() {
        let log = "(./main.tex\nPackage hyperref Warning: Token not allowed in a PDF string\n(hyperref)                removing `math shift' on input line 9.\n)";
        let d = parse_tex_log(log);
        assert_eq!(d[0].source, "hyperref");
        assert_eq!(d[0].line, Some(9));
        assert!(d[0].message.contains("removing"));
    }

    #[test]
    fn indented_warning_lines_and_package_lines() {
        // ifplatform breaks its warnings itself; shellesc's line 73 is a line of shellesc.sty.
        let log = "(./main.tex (minted.sty (shellesc.sty\n\nPackage shellesc Warning: Shell escape disabled on input line 73.\n\n)\
            (ifplatform.sty\n\nPackage ifplatform Warning: \n    shell escape is disabled, so I can only detect \\ifwindows.\n\n)\
            )\nrunsystem(mkdir _minted-main)...disabled (restricted).\n\nPackage foo Warning: Own text on input line 9.\n)";
        let d = parse_tex_log(log);
        assert!(d.iter().all(|x| !x.message.trim().is_empty()), "{d:#?}");
        let at = |m: &str| {
            d.iter().find(|x| x.message.contains(m)).map(|x| (x.file.as_deref(), x.line)).unwrap_or_else(|| panic!("{m}: {d:#?}"))
        };
        assert_eq!(at("Shell escape disabled"), (Some("main.tex"), None));
        assert_eq!(at("shell escape is disabled, so I can only detect \\ifwindows"), (Some("main.tex"), None));
        assert_eq!(at("Own text"), (Some("main.tex"), Some(9)));
        assert_eq!(at(SHELL_ESCAPE_REFUSED), (Some("main.tex"), None));
        assert!(d.iter().any(|x| x.message == format!("{SHELL_ESCAPE_REFUSED} “mkdir _minted-main”")), "{d:#?}");
    }

    #[test]
    fn shell_escape_notes_fold_into_the_error_that_needs_it() {
        let log = "(./main.tex\nPackage shellesc Warning: Shell escape disabled on input line 2.\n\
            runsystem(pdfcrop x.pdf)...disabled.\nLaTeX Warning: Reference `a' on page 1 undefined on input line 5.\n)";
        // Without an error, the package went on without it: notes that say why.
        let mut notes = parse_tex_log(log);
        fold_shell_escape(&mut notes);
        let shell: Vec<_> = notes.iter().filter(|x| is_about_shell_escape(x)).collect();
        assert_eq!(shell.len(), 2, "{notes:#?}");
        assert!(shell.iter().all(|x| x.severity == Severity::Info && x.hint.as_deref().is_some_and(|h| h.contains("shell escape"))));
        // With minted's error they only repeat it.
        let mut d = parse_tex_log(
            &log.replace("\n)", "\n./main.tex:3: Package minted Error: You must invoke LaTeX with the -shell-escape flag.\n)"),
        );
        fold_shell_escape(&mut d);
        assert_eq!(d.len(), 2, "{d:#?}");
        assert!(d[0].source == "minted" && d[1].message.starts_with("Reference `a'"), "{d:#?}");
    }

    #[test]
    fn null_device_probe_and_empty_messages_are_dropped() {
        // Real Tectonic output on Windows: ifplatform opening `nul:`, and the warning
        // whose text (`runsystem(…)…disabled.`) is on the next line.
        let out = "warning: open of input nul: failed\ncaused by: Unzulässige Funktion. (os error 1)\n\
            warning: main.tex:4: \nrunsystem(if not exist _minted-main mkdir _minted-main)...disabled.\nwarning: \n";
        assert!(parse_tectonic(out).is_empty(), "{:#?}", parse_tectonic(out));
        // Any other file that can't be opened is still reported.
        assert_eq!(parse_tectonic("warning: open of input null.tex failed\ncaused by: not found (os error 2)\n").len(), 1);
    }

    #[test]
    fn package_error_source() {
        let log = "(./main.tex\n./main.tex:5: Package babel Error: Unknown option `klingon'.\n)";
        let d = parse_tex_log(log);
        assert_eq!(d[0].source, "babel");
    }

    #[test]
    fn windows_paths() {
        let (f, l, m) = split_file_line("C:/Users/n/thesis.tex:42: Missing $ inserted").unwrap();
        assert_eq!((f.as_str(), l, m), ("C:/Users/n/thesis.tex", 42, "Missing $ inserted"));
        assert!(split_file_line("note: 12: nothing").is_none());
    }

    #[test]
    fn tectonic_offline() {
        let d = parse_tectonic("error: failed to fetch https://relay.fullyjustified.net/default_bundle.tar\n    caused by: error sending request for url\nerror: error sending request for url (https://relay.fullyjustified.net/): dns error\n");
        assert!(d.iter().any(|d| d.hint.as_deref().is_some_and(|h| h.contains("internet connection"))));
    }

    #[test]
    fn bib_logs() {
        let d = parse_bib_log("Warning--I didn't find a database entry for \"nokey\"\n", false);
        assert_eq!(d[0].source, "BibTeX");
        assert!(d[0].hint.as_deref().unwrap().contains("“nokey”"));
        let d = parse_bib_log("INFO - This is Biber 2.19\n[12] Utils.pm:410> WARN - I didn't find a database entry for 'x' (section 0)\n[13] ERROR - Cannot find 'refs.bib'!\n", true);
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(d[0].source, "Biber");
        assert!(d[0].hint.as_deref().unwrap().contains(".bib file couldn't be found"));
    }

    #[test]
    fn missing_package_without_noise() {
        // Real pdfLaTeX log excerpt (-file-line-error).
        let log = "(./main.tex\nLaTeX2e <2023-11-01>\n! LaTeX Error: File `nonexistentpkg.sty' not found.\n\nType X to quit or <RETURN> to proceed,\nor enter new name. (Default extension: sty)\n\nEnter file name: \n./main.tex:3: Emergency stop.\n<read *> \n         \nl.3 \\begin\n             {document}\n*** (cannot \\read from terminal in nonstop modes)\n\n./main.tex:3:  ==> Fatal error occurred, no output PDF file produced!\n";
        let d = parse_tex_log(log);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].message.contains("nonexistentpkg.sty"));
        assert_eq!(d[0].file.as_deref(), Some("main.tex"));
        assert_eq!(d[0].line, Some(3));
    }

    #[test]
    fn overfull_box() {
        let d = parse_tex_log("(./main.tex\nOverfull \\hbox (12.0pt too wide) in paragraph at lines 20--22\n)");
        assert_eq!(d[0].line, Some(20));
        assert_eq!(d[0].severity, Severity::Warning);
        assert!(d[0].hint.is_some());
    }

    #[test]
    fn biblatex_bibtex_fallback_is_only_a_note() {
        let log = "Package biblatex Warning: Using fall-back BibTeX(8) backend:
(biblatex)                functionality may be reduced/unavailable.
";
        let d = parse_tex_log(log);
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].severity, Severity::Info);
        assert!(d[0].hint.as_deref().is_some_and(|h| h.contains("Biber")), "{d:?}");
    }

    #[test]
    fn missing_package_points_at_usepackage() {
        // Same real log as above: TeX reports l.3, the package is loaded on line 2.
        let log = "(./main.tex\nLaTeX2e <2023-11-01>\n! LaTeX Error: File `nonexistentpkg.sty' not found.\n\nType X to quit or <RETURN> to proceed,\nor enter new name. (Default extension: sty)\n\nEnter file name: \n./main.tex:3: Emergency stop.\n<read *> \n         \nl.3 \\begin\n             {document}\n*** (cannot \\read from terminal in nonstop modes)\n\n./main.tex:3:  ==> Fatal error occurred, no output PDF file produced!\n";
        let mut d = parse_tex_log(log);
        let src = "\\documentclass{article}\n\\usepackage{nonexistentpkg}\n\\begin{document}\nHi\n\\end{document}\n";
        locate_missing_files(&mut d, |f| (f == "main.tex").then(|| src.to_string()));
        assert_eq!((d[0].line, d[0].column, d[0].end_column), (Some(2), Some(13), Some(27)), "{d:?}");
    }

    #[test]
    fn missing_package_tectonic_and_lists() {
        let mut d = parse_tectonic("error: main.tex:5: LaTeX Error: File `foobar.sty' not found.\n");
        let src = "\\documentclass{article}\n% \\usepackage{foobar}\n\\usepackage[utf8]{inputenc}\n\\usepackage[a, b=[c]]{amsmath,\n  foobar , graphicx}\n\\begin{document}\n";
        locate_missing_files(&mut d, |_| Some(src.to_string()));
        assert_eq!((d[0].line, d[0].column, d[0].end_column), (Some(5), Some(3), Some(9)), "{d:?}");
    }

    #[test]
    fn missing_class_and_fallback() {
        let mut d = parse_tectonic("error: main.tex:1: LaTeX Error: File `fancyclass.cls' not found.\n");
        locate_missing_files(&mut d, |_| Some("ä \\documentclass[12pt]{fancyclass}\n".into()));
        assert_eq!((d[0].line, d[0].column), (Some(1), Some(24)));
        // Not loaded in that file (e.g. a nested \input): TeX's line stays.
        let mut d = parse_tectonic("error: main.tex:7: LaTeX Error: File `other.sty' not found.\n");
        locate_missing_files(&mut d, |_| Some("\\usepackage{otherx}\n\\usepackagex{other}\n".into()));
        assert_eq!((d[0].line, d[0].column), (Some(7), None));
    }

    #[test]
    fn microtype_is_not_recommended_to_a_document_that_loads_it() {
        let log = "Overfull \\hbox (12.0pt too wide) in paragraph at lines 5--6\n";
        let mut d = parse_tex_log_in(log, None);
        let before = d[0].hint.clone().unwrap();
        assert!(before.ends_with(OR_MICROTYPE), "{before}");
        drop_advice_already_followed(&mut d, log);
        assert_eq!(d[0].hint.as_deref(), Some(before.as_str()));
        drop_advice_already_followed(&mut d, "(/usr/share/texmf/tex/latex/microtype/microtype.sty\n");
        assert_eq!(
            d[0].hint.as_deref(),
            Some("A line sticks out into the margin. Rephrase it, or allow hyphenation (e.g. long URLs with \\url{…}).")
        );
    }

    #[test]
    fn explains_variable_fonts() {
        let h = hint_for("the xdvipdfmx engine had an unrecoverable error: Invalid font: -1 (0)").unwrap();
        assert!(h.contains("variable font"));
    }

    #[test]
    fn a_crash_in_the_pdf_writer_points_to_variable_fonts() {
        assert!(crash_hint("note: Running TeX ...\nnote: Running xdvipdfmx ...\n").contains("variable font"));
        assert!(!crash_hint("note: Running xdvipdfmx ...\nnote: Running TeX ...\n").contains("variable font"));
        assert!(!crash_hint("").contains("variable font"));
    }
}
