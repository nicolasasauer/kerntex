//! A second look at a LaTeX build's problems with the project in hand: which
//! line of the project a problem comes from, even when TeX stopped deep inside a
//! package; what really caused it; and fixes the user can apply with one click.
//!
//! It works on kinds of problems, not on single messages:
//! * An error inside a package's file is traced back through the log's chain of
//!   open files to the `\usepackage` (`\documentclass`, `\input` …) in the
//!   project that loaded the package.
//! * `Undefined control sequence` names the command that is really undefined
//!   (TeX's own message only shows where it was used).
//! * Code, driver files and driver options for another TeX engine (pdfTeX,
//!   XeTeX, LuaTeX) are recognised, and the option that causes it is found in
//!   the project, whichever package it is given to.
//! * An undefined command that a common package provides gets "load the package".
//! * A package's warning without a line points at where the package is loaded.

use super::diagnostics::{
    find_loaded_name, fold_shell_escape, is_about_shell_escape, Diagnostic, ErrorSite, Fix, LogTrace, Severity, TextEdit,
};
use super::project::BUILD_DIR;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexEngine {
    PdfTex,
    XeTex,
    LuaTex,
}

impl TexEngine {
    pub fn name(self) -> &'static str {
        match self {
            TexEngine::PdfTex => "pdfTeX",
            TexEngine::XeTex => "XeTeX",
            TexEngine::LuaTex => "LuaTeX",
        }
    }

    /// Whether a graphics/color/hyperref driver works with this engine.
    fn accepts_driver(self, driver: &str) -> bool {
        match self {
            TexEngine::PdfTex => driver == "pdftex",
            TexEngine::XeTex => matches!(driver, "xetex" | "dvipdfmx"),
            // pdftex.def hands over to luatex.def by itself.
            TexEngine::LuaTex => matches!(driver, "luatex" | "pdftex"),
        }
    }

    /// The KernTeX setting that compiles with this engine: (engine, flavor, label).
    fn setting(self) -> (&'static str, Option<&'static str>, &'static str) {
        match self {
            TexEngine::XeTex => ("tectonic", None, "Compile with Tectonic (XeTeX)"),
            TexEngine::PdfTex => ("latexmk", Some("pdflatex"), "Compile with latexmk (pdfLaTeX)"),
            TexEngine::LuaTex => ("latexmk", Some("lualatex"), "Compile with latexmk (LuaLaTeX)"),
        }
    }
}

/// Driver names as packages take them as options (`\usepackage[pdftex]{graphicx}`)
/// and as their driver files are called (`pdftex.def`, `pgfsys-xetex.def`, `hluatex.def`).
const DRIVERS: &[&str] = &["pdftex", "xetex", "luatex", "dvips", "dvipdfm", "dvipdfmx", "dvisvgm", "vtex", "textures"];

fn engine_of_driver(driver: &str) -> Option<TexEngine> {
    match driver {
        "pdftex" => Some(TexEngine::PdfTex),
        "xetex" => Some(TexEngine::XeTex),
        "luatex" => Some(TexEngine::LuaTex),
        _ => None,
    }
}

/// `pgfsys-pdftex.def` → "pdftex"; `hxetex.def` → "xetex"; `pdftex.def` → "pdftex".
fn driver_of_file(name: &str) -> Option<&'static str> {
    let base = basename(name).to_lowercase();
    let stem = base.strip_suffix(".def")?;
    let last = stem.rsplit('-').next().unwrap_or(stem);
    let candidates = [stem, last, stem.strip_prefix('h').unwrap_or(stem)];
    DRIVERS.iter().copied().find(|d| candidates.contains(d))
}

/// The engine whose own primitive a command is: `\pdfobj` → pdfTeX, `\XeTeXrevision` → XeTeX,
/// `\directlua` → LuaTeX.
fn engine_of_command(cs: &str) -> Option<TexEngine> {
    let n = cs.strip_prefix('\\')?;
    if n.starts_with("pdf") && n.len() > 3 {
        Some(TexEngine::PdfTex)
    } else if n.starts_with("XeTeX") && n.len() > 5 {
        Some(TexEngine::XeTex)
    } else if ["directlua", "latelua", "luatex", "luaescapestring", "luafunction"].iter().any(|p| n.starts_with(p)) {
        Some(TexEngine::LuaTex)
    } else {
        None
    }
}

/// Engines a message says are required ("fontspec requires either XeTeX or LuaTeX").
fn required_engines(msg: &str) -> Vec<TexEngine> {
    let m = msg.to_lowercase();
    let demands = ["requires", "required", "only works", "only be used", "must be run", "must be compiled", "needs"];
    if !demands.iter().any(|d| m.contains(d)) {
        return vec![];
    }
    let mut out = vec![];
    for (words, e) in
        [(["xetex", "xelatex"], TexEngine::XeTex), (["luatex", "lualatex"], TexEngine::LuaTex), (["pdftex", "pdflatex"], TexEngine::PdfTex)]
    {
        if words.iter().any(|w| m.contains(w)) {
            out.push(e);
        }
    }
    out
}

/// Commands of popular packages, for "\x is undefined: load the package".
const COMMAND_PACKAGES: &[(&str, &str)] = &[
    ("includegraphics", "graphicx"),
    ("graphicspath", "graphicx"),
    ("rotatebox", "graphicx"),
    ("scalebox", "graphicx"),
    ("resizebox", "graphicx"),
    ("textcolor", "xcolor"),
    ("color", "xcolor"),
    ("colorbox", "xcolor"),
    ("definecolor", "xcolor"),
    ("pagecolor", "xcolor"),
    ("rowcolor", "colortbl"),
    ("cellcolor", "colortbl"),
    ("href", "hyperref"),
    ("hypersetup", "hyperref"),
    ("autoref", "hyperref"),
    ("nolinkurl", "hyperref"),
    ("url", "url"),
    ("toprule", "booktabs"),
    ("midrule", "booktabs"),
    ("bottomrule", "booktabs"),
    ("cmidrule", "booktabs"),
    ("multirow", "multirow"),
    ("makecell", "makecell"),
    ("mathbb", "amssymb"),
    ("mathfrak", "amssymb"),
    ("checkmark", "amssymb"),
    ("text", "amsmath"),
    ("eqref", "amsmath"),
    ("operatorname", "amsmath"),
    ("DeclareMathOperator", "amsmath"),
    ("boldsymbol", "amsmath"),
    ("bm", "bm"),
    ("SI", "siunitx"),
    ("si", "siunitx"),
    ("num", "siunitx"),
    ("qty", "siunitx"),
    ("unit", "siunitx"),
    ("ang", "siunitx"),
    ("ce", "mhchem"),
    ("cref", "cleveref"),
    ("Cref", "cleveref"),
    ("enquote", "csquotes"),
    ("addbibresource", "biblatex"),
    ("printbibliography", "biblatex"),
    ("autocite", "biblatex"),
    ("textcite", "biblatex"),
    ("parencite", "biblatex"),
    ("citep", "natbib"),
    ("citet", "natbib"),
    ("tikz", "tikz"),
    ("usetikzlibrary", "tikz"),
    ("lstinline", "listings"),
    ("lstset", "listings"),
    ("lstinputlisting", "listings"),
    ("captionof", "caption"),
    ("captionsetup", "caption"),
    ("subcaption", "subcaption"),
    ("FloatBarrier", "placeins"),
    ("onehalfspacing", "setspace"),
    ("doublespacing", "setspace"),
    ("singlespacing", "setspace"),
    ("newgeometry", "geometry"),
    ("restoregeometry", "geometry"),
    ("fancyhead", "fancyhdr"),
    ("fancyfoot", "fancyhdr"),
    ("fancyhf", "fancyhdr"),
    ("setmainfont", "fontspec"),
    ("setsansfont", "fontspec"),
    ("setmonofont", "fontspec"),
    ("todo", "todonotes"),
    ("lipsum", "lipsum"),
    ("blindtext", "blindtext"),
    ("sout", "ulem"),
    ("hl", "soul"),
    ("cancel", "cancel"),
    ("euro", "eurosym"),
    ("degree", "gensymb"),
    ("xspace", "xspace"),
    ("ifthenelse", "ifthen"),
    ("marginnote", "marginnote"),
    ("gls", "glossaries"),
    ("printglossaries", "glossaries"),
    ("makeglossaries", "glossaries"),
    ("nomenclature", "nomencl"),
    ("printnomenclature", "nomencl"),
    ("subfloat", "subfig"),
    ("pgfplotsset", "pgfplots"),
    ("adjustbox", "adjustbox"),
    ("tcbox", "tcolorbox"),
    ("newtcolorbox", "tcolorbox"),
    ("newcolumntype", "array"),
    ("arraybackslash", "array"),
    ("mathscr", "mathrsfs"),
    ("ding", "pifont"),
    ("faIcon", "fontawesome5"),
    ("qrcode", "qrcode"),
];

/// What the analysis has to go on besides the diagnostics.
pub struct Build<'a> {
    pub trace: &'a LogTrace,
    pub engine: TexEngine,
    /// How KernTeX ran it, e.g. "Tectonic" or "latexmk (pdfLaTeX)".
    pub engine_label: &'a str,
    pub main_file: &'a str,
    /// The user allowed shell escape for this project and the engine got it (latexmk).
    pub shell_escape: bool,
}

/// Re-locates, explains and adds fixes to the LaTeX diagnostics of a build.
/// `read` returns the text of a project file (project-relative path). Call
/// before [`super::diagnostics::mark_foreign_files`].
pub fn explain(diags: &mut Vec<Diagnostic>, build: &Build, read: impl Fn(&str) -> Option<String>) {
    let mut sources = Sources::new(build, read);
    let options = sources.mismatched_driver_options(build.engine);
    let mut options_explained = false;
    let mut used = vec![false; build.trace.errors.len()];

    for d in diags.iter_mut().filter(|d| d.severity == Severity::Error) {
        let Some(k) = matching_site(d, &build.trace.errors, &used) else { continue };
        used[k] = true;
        let site = &build.trace.errors[k];
        explain_error(d, site, build, &mut sources, &options, &mut options_explained);
    }

    // A driver option for another engine is wrong even when the build survived it
    // (wrong colours, links or pictures).
    if !options.is_empty() && !options_explained {
        let first = &options[0];
        diags.push(Diagnostic {
            severity: Severity::Warning,
            source: "KernTeX".into(),
            file: Some(first.file.clone()),
            line: Some(first.line),
            column: Some(first.column),
            end_line: Some(first.line),
            end_column: Some(first.end_column),
            message: format!("The option “{}” is for {}, but this project is compiled with {}", first.option, driver_engine_name(&first.option), build.engine.name()),
            hint: Some(format!(
                "Driver options tell packages which TeX engine produces the PDF. This project is compiled with {} ({}), so pictures, colours or links may come out wrong or the build may stop. Remove the option: packages pick the right driver by themselves.",
                build.engine.name(),
                build.engine_label
            )),
            fixes: vec![remove_options_fix(&options, &mut sources)],
        });
    }

    for d in diags.iter_mut().filter(|d| d.severity == Severity::Error) {
        locate_package_error(d, &mut sources);
        if d.source == "minted" && is_about_shell_escape(d) {
            explain_minted(d, build, &mut sources);
        }
    }

    for d in diags.iter_mut().filter(|d| d.severity != Severity::Error) {
        locate_package_message(d, &mut sources);
    }
    fold_shell_escape(diags);
    diags.sort_by_key(|d| d.severity);
}

/// `\PackageError` while the package loads (minted's in `\AtEndOfPackage`) is
/// reported on the line TeX had read up to: `\usepackage` looks ahead for an
/// optional `[version]`, so that's the next line, often another `\usepackage`.
/// Point such an error at the `\usepackage` of the package that raised it.
fn locate_package_error(d: &mut Diagnostic, sources: &mut Sources) {
    let (Some(file), Some(line)) = (d.file.clone(), d.line) else { return };
    if d.column.is_some() || !d.message.starts_with(&format!("Package {} Error", d.source)) {
        return; // located already, or not a package's error
    }
    let Some(text) = sources.get(&file) else { return };
    let code = blank_comments(&text);
    let Some(cmd) = load_commands(&text).into_iter().find(|c| c.is_package && c.names.items.iter().any(|&(s, e)| text[s..e] == d.source))
    else {
        return;
    };
    let (cmd_line, _) = position(&text, cmd.start);
    // TeX's line: the command's own, or the next line with code after it.
    let after = skip_ws(&code, cmd.names.close + 1);
    let next_code_line = if after < code.len() { position(&text, after).0 } else { cmd_line };
    if line != cmd_line && line != next_code_line {
        return;
    }
    let Some(&(s, e)) = cmd.names.items.iter().find(|&&(s, e)| text[s..e] == d.source) else { return };
    let (l, column) = position(&text, s);
    set_location(d, &file, l, column, column + utf16_len(&text[s..e]));
    // The "near …" snippet showed TeX's line, which is no longer the one meant.
    if let Some(idx) = d.message.find(" — near “") {
        d.message.truncate(idx);
    }
}

/// minted runs Pygments (a Python program) for its colours, which needs shell
/// escape. listings highlights code within TeX; or the user allows shell escape
/// for the project, which only latexmk gets (Tectonic stays in its sandbox).
fn explain_minted(d: &mut Diagnostic, build: &Build, sources: &mut Sources) {
    if build.shell_escape {
        // Allowed, and TeX still refused: something outside KernTeX turns it off.
        d.hint = Some("Shell escape is allowed for this project, but TeX still didn't run Pygments. A latexmkrc in the project or your TeX distribution's settings may turn it off (MiKTeX: Console → Settings), or switch to listings, which needs no shell escape.".into());
        return;
    }
    d.message = "minted needs shell escape, which is off for this project".into();
    let tectonic = build.engine_label.starts_with("Tectonic");
    let sandbox = if tectonic { " Tectonic also runs in a sandbox that keeps documents inside the project." } else { "" };
    let mut hint = format!(
        "minted colours code with Pygments, a Python program it runs while compiling (“shell escape”). KernTeX compiles without shell escape, because with it a document can run any program on your computer and read or change your files.{sandbox} The package listings colours code within TeX and needs nothing of that."
    );
    let usage = minted_usage(sources);
    let fix = match &usage {
        Usage::None => {
            hint.push_str(" Nothing in the project uses minted, so the line can go.");
            let label = if sources.loads_package("xcolor") {
                "Remove \\usepackage{minted}"
            } else {
                "Replace \\usepackage{minted} with \\usepackage{xcolor}"
            };
            minted_package_fix(sources, &[], label)
        }
        Usage::Convertible(edits) => {
            hint.push_str(" “Switch to listings” turns minted's code blocks into listings ones; languages listings doesn't know are shown without colours.");
            minted_package_fix(sources, edits, "Switch from minted to listings")
        }
        Usage::Blocked(what) => {
            hint.push_str(&format!(
                " This project uses {what}, which can't be switched automatically: replace \\begin{{minted}}{{lang}} with \\begin{{lstlisting}}[language=lang] (and \\mintinline with \\lstinline) by hand."
            ));
            None
        }
    };
    let with = if tectonic { ", compiled with latexmk (needs TeX Live or MiKTeX)" } else { "" };
    hint.push_str(&format!(
        " To keep minted, allow shell escape for this project{with}, and only for documents you trust: Python and Pygments must be installed."
    ));
    let label = if tectonic { "Allow shell escape (compile with latexmk)" } else { "Allow shell escape for this project" };
    d.hint = Some(hint);
    d.fixes = fix.into_iter().chain([Fix::AllowShellEscape { label: label.into() }]).collect();
}

enum Usage {
    None,
    /// Edits that turn every use into listings.
    Convertible(Vec<TextEdit>),
    /// Something without a listings counterpart, e.g. "\\setminted".
    Blocked(String),
}

/// pygments lexer names → listings languages.
const LISTINGS_LANGUAGES: &[(&[&str], &str)] = &[
    (&["python", "py", "python3", "py3", "ipython"], "Python"),
    (&["java"], "Java"),
    (&["c"], "C"),
    (&["cpp", "c++", "cxx"], "C++"),
    (&["bash", "sh", "shell", "zsh"], "bash"),
    (&["tex", "latex"], "TeX"),
    (&["html"], "HTML"),
    (&["xml"], "XML"),
    (&["sql"], "SQL"),
    (&["matlab"], "Matlab"),
    (&["octave"], "Octave"),
    (&["r", "rout"], "R"),
    (&["ruby", "rb"], "Ruby"),
    (&["perl", "pl"], "Perl"),
    (&["php"], "PHP"),
    (&["haskell", "hs"], "Haskell"),
    (&["fortran"], "Fortran"),
    (&["lisp", "common-lisp", "cl"], "Lisp"),
    (&["pascal"], "Pascal"),
    (&["delphi"], "Delphi"),
    (&["prolog"], "Prolog"),
    (&["erlang"], "erlang"),
    (&["make", "makefile"], "make"),
    (&["ocaml"], "Caml"),
    (&["tcl"], "tcl"),
    (&["vhdl"], "VHDL"),
    (&["verilog"], "Verilog"),
    (&["awk"], "Awk"),
    (&["gnuplot"], "Gnuplot"),
    (&["mathematica"], "Mathematica"),
    (&["scilab"], "Scilab"),
    (&["ada"], "Ada"),
    (&["cobol"], "Cobol"),
    (&["postscript"], "PostScript"),
    (&["xslt"], "XSLT"),
    (&["vbscript"], "VBScript"),
    (&["sparql"], "SPARQL"),
    (&["csh", "tcsh"], "csh"),
    (&["ksh"], "ksh"),
];

/// minted's options that listings has too (as listings names them).
fn listings_option(key: &str, value: Option<&str>) -> Option<String> {
    let on = value.is_none_or(|v| v.trim() == "true");
    Some(match (key, value) {
        ("linenos", _) if on => "numbers=left".into(),
        ("linenos", _) => String::new(),
        ("breaklines", _) if on => "breaklines=true".into(),
        ("breaklines", _) => String::new(),
        ("autogobble", _) => String::new(),
        ("frame", Some(v)) if ["single", "lines", "leftline", "topline", "bottomline", "none"].contains(&v.trim()) => {
            format!("frame={}", v.trim())
        }
        ("fontsize", Some(v)) => format!("basicstyle=\\ttfamily{}", v.trim()),
        ("tabsize" | "firstnumber" | "firstline" | "lastline" | "gobble", Some(v)) => format!("{key}={}", v.trim()),
        ("mathescape", _) if on => "mathescape=true".into(),
        ("escapeinside", Some(v)) => format!("escapeinside={}", v.trim()),
        _ => return None,
    })
}

/// minted's commands that listings has no one-to-one counterpart for.
const MINTED_ONLY: &[&str] = &[
    "\\setminted",
    "\\setmintedinline",
    "\\usemintedstyle",
    "\\newminted",
    "\\newmint",
    "\\newmintinline",
    "\\newmintedfile",
    "\\listoflistings",
    "\\begin{listing}",
    "\\mint{",
    "\\mint[",
];

/// How the project uses minted, and the edits that switch it to listings.
fn minted_usage(sources: &mut Sources) -> Usage {
    let defined = sources.defined_lst_languages();
    let mut edits = vec![];
    for file in sources.files.clone() {
        let Some(text) = sources.get(&file) else { continue };
        let code = blank_comments(&text);
        let code_str = String::from_utf8_lossy(&code);
        let mut i = 0;
        while let Some(at) = code_str[i..].find('\\').map(|p| p + i) {
            let rest = &code_str[at..];
            let whole = |c: &str| {
                rest.starts_with(c)
                    && (c.ends_with(['{', '[', '}']) || !rest.as_bytes().get(c.len()).is_some_and(|b| b.is_ascii_alphabetic()))
            };
            if let Some(what) = MINTED_ONLY.iter().find(|c| whole(c)) {
                return Usage::Blocked(what.trim_end_matches(['{', '[']).to_string());
            }
            let (command, replacement) = if rest.starts_with("\\begin{minted}") {
                ("\\begin{minted}", "\\begin{lstlisting}")
            } else if rest.starts_with("\\mintinline") && !rest.as_bytes().get(11).is_some_and(|b| b.is_ascii_alphabetic()) {
                ("\\mintinline", "\\lstinline")
            } else if rest.starts_with("\\inputminted") && !rest.as_bytes().get(12).is_some_and(|b| b.is_ascii_alphabetic()) {
                ("\\inputminted", "\\lstinputlisting")
            } else {
                i = at + 1;
                continue;
            };
            // `[options]{language}` after the command.
            let mut j = skip_ws(&code, at + command.len());
            let mut options: Vec<String> = vec![];
            if code.get(j) == Some(&b'[') {
                let Some(list) = read_list(&code, j, b'[', b']') else { return Usage::Blocked(command.into()) };
                for &(s, e) in &list.items {
                    let item = &text[s..e];
                    let (key, value) = item.split_once('=').map_or((item.trim(), None), |(k, v)| (k.trim(), Some(v)));
                    match listings_option(key, value) {
                        Some(o) if o.is_empty() => {}
                        Some(o) => options.push(o),
                        None => return Usage::Blocked(format!("{command} with the option “{key}”")),
                    }
                }
                j = skip_ws(&code, list.close + 1);
            }
            let Some(lang) = read_list(&code, j, b'{', b'}') else { return Usage::Blocked(command.into()) };
            let lexer = text[lang.open + 1..lang.close].trim();
            if let Some(name) = listings_language(lexer, &defined) {
                options.insert(0, format!("language={name}"));
            }
            let new = if options.is_empty() { replacement.to_string() } else { format!("{replacement}[{}]", options.join(", ")) };
            edits.push(text_edit(&file, &text, at, lang.close + 1, new));
            i = lang.close + 1;
            if command == "\\begin{minted}" {
                // The code itself is verbatim: skip to its end.
                let Some(end) = code_str[i..].find("\\end{minted}").map(|p| p + i) else { return Usage::Blocked(command.into()) };
                edits.push(text_edit(&file, &text, end, end + "\\end{minted}".len(), "\\end{lstlisting}".into()));
                i = end + "\\end{minted}".len();
            }
        }
    }
    if edits.is_empty() {
        Usage::None
    } else {
        Usage::Convertible(edits)
    }
}

fn listings_language(lexer: &str, defined: &[String]) -> Option<String> {
    let lower = lexer.to_lowercase();
    if let Some(name) = defined.iter().find(|d| d.to_lowercase() == lower) {
        return Some(name.clone());
    }
    LISTINGS_LANGUAGES.iter().find(|(names, _)| names.contains(&lower.as_str())).map(|(_, l)| l.to_string())
}

fn text_edit(file: &str, text: &str, s: usize, e: usize, new: String) -> TextEdit {
    let (line, column) = position(text, s);
    let (end_line, end_column) = position(text, e);
    TextEdit { file: file.into(), line, column, end_line, end_column, old: text[s..e].into(), new }
}

/// Replaces `\usepackage{minted}` and, with `uses`, its usages: by listings
/// (unless the project loads it already) and by xcolor, which minted loads and
/// documents often rely on.
/// minted before v3 (TeX Live 2023 and older) writes its `.pyg` file into the
/// build folder (`-outdir`) but runs Pygments in the project folder, so even
/// with shell escape allowed it fails: "Missing Pygments output", or with
/// `cache=false` no message at all and no pages. Its `outputdir` option names
/// the build folder. Call after [`explain`] with the TeX log.
pub fn explain_old_minted(diags: &mut Vec<Diagnostic>, build: &Build, tex_log: &str, read: impl Fn(&str) -> Option<String>) {
    let old_minted = tex_log.lines().any(|l| l.starts_with("Package: minted ") && l.contains(" v2."));
    if !build.shell_escape || !old_minted || !tex_log.contains("runsystem(pygmentize") {
        return;
    }
    let mut sources = Sources::new(build, read);
    let found = sources.files.clone().into_iter().find_map(|f| {
        let text = sources.get(&f)?;
        let cmd = load_commands(&text).into_iter().find(|c| c.is_package && c.names.items.iter().any(|&(s, e)| &text[s..e] == "minted"))?;
        Some((f, text, cmd))
    });
    let Some((file, text, cmd)) = found else { return };
    if text[cmd.start..cmd.names.close].contains("outputdir") {
        return;
    }
    let out = format!("{BUILD_DIR}/out");
    let message = "minted can't find the code Pygments coloured".to_string();
    let hint = format!(
        "Older minted versions (before 3.0) look for Pygments' files in the project folder, but KernTeX builds in {out}. Add the option outputdir={out} to \\usepackage{{minted}}, or update minted (TeX Live 2024 or newer)."
    );
    let fixes = if cmd.names.items.len() == 1 {
        let name_end = text[cmd.start + 1..].find(|c: char| !c.is_ascii_alphabetic()).map_or(text.len(), |i| cmd.start + 1 + i);
        let existing = cmd.options.as_ref().filter(|o| o.bracket).map(|o| text[o.open + 1..o.close].trim().to_string()).unwrap_or_default();
        let options = if existing.is_empty() { format!("outputdir={out}") } else { format!("outputdir={out}, {existing}") };
        let new = format!("{}[{options}]{{minted}}", &text[cmd.start..name_end]);
        vec![Fix::Edit {
            label: format!("Add outputdir={out} to \\usepackage{{minted}}"),
            edits: vec![text_edit(&file, &text, cmd.start, cmd.names.close + 1, new)],
        }]
    } else {
        vec![]
    };
    if let Some(d) = diags.iter_mut().find(|d| d.source == "minted" && d.message.contains("Missing Pygments output")) {
        d.message = message;
        d.hint = Some(hint);
        d.fixes = fixes;
        return;
    }
    let (line, column) = position(&text, cmd.start);
    let (end_line, end_column) = position(&text, cmd.names.close + 1);
    diags.insert(
        0,
        Diagnostic {
            severity: Severity::Error,
            source: "minted".into(),
            file: Some(file),
            line: Some(line),
            column: Some(column),
            end_line: Some(end_line),
            end_column: Some(end_column),
            message,
            hint: Some(hint),
            fixes,
        },
    );
}

fn minted_package_fix(sources: &mut Sources, uses: &[TextEdit], label: &str) -> Option<Fix> {
    let mut lines: Vec<&str> = vec![];
    if !sources.loads_package("xcolor") {
        lines.push("\\usepackage{xcolor}");
    }
    if !uses.is_empty() && !sources.loads_package("listings") {
        lines.push("\\usepackage{listings}");
        lines.push("\\lstset{basicstyle=\\ttfamily, columns=fullflexible, keepspaces=true}");
    }
    let (file, text, cmd) = sources.files.clone().into_iter().find_map(|f| {
        let text = sources.get(&f)?;
        let cmd = load_commands(&text).into_iter().find(|c| c.is_package && c.names.items.iter().any(|&(s, e)| &text[s..e] == "minted"))?;
        Some((f, text, cmd))
    })?;
    let package_edit = if lines.is_empty() {
        let Some(Fix::Edit { edits, .. }) = remove_package_fix(&file, &text, "minted") else { return None };
        edits.into_iter().next()?
    } else {
        // The command without minted (nothing if it loads only minted), then the new lines.
        let (start, end) = (cmd.start, cmd.names.close + 1);
        let kept = if cmd.names.items.len() == 1 {
            String::new()
        } else {
            let k = cmd.names.items.iter().position(|&(s, e)| &text[s..e] == "minted")?;
            let mut command = text[start..end].to_string();
            for (s, e) in removal_ranges(&cmd.names, &[k]).into_iter().rev() {
                command.replace_range(s - start..e - start, "");
            }
            format!("{command}\n")
        };
        text_edit(&file, &text, start, end, format!("{kept}{}", lines.join("\n")))
    };
    let mut edits = uses.to_vec();
    edits.push(package_edit);
    Some(Fix::Edit { label: label.into(), edits })
}

fn explain_error(
    d: &mut Diagnostic,
    site: &ErrorSite,
    build: &Build,
    sources: &mut Sources,
    options: &[DriverOption],
    options_explained: &mut bool,
) {
    let engine = build.engine;
    // The message with the undefined command named.
    let mut base = site.message.clone();
    if let Some(cs) = &site.undefined {
        if base.starts_with("Undefined control sequence") && !base.contains(cs.as_str()) {
            base = format!("Undefined control sequence {cs}");
        }
    }

    // Where the project comes in: the innermost project file, and what it loaded.
    let project_at = site.chain.iter().rposition(|(_, p)| p.is_some());
    let in_package = project_at.is_some_and(|p| p + 1 < site.chain.len());
    let package = project_at.filter(|_| in_package).and_then(|p| {
        let loader = site.chain[p].1.clone()?;
        let loaded = basename(&site.chain[p + 1].0).to_string();
        Some((loader, loaded))
    });
    let package_name = package.as_ref().map(|(_, loaded)| stem(loaded).to_string());

    // Another engine's code: by the undefined command, a driver file in the chain, or the message.
    let wrong_command = site.undefined.as_deref().and_then(engine_of_command).filter(|e| *e != engine);
    let wrong_driver = site.chain.iter().rev().find_map(|(raw, _)| driver_of_file(raw).filter(|d| !engine.accepts_driver(d)));
    let required = required_engines(&site.message);
    let required_other = !required.is_empty() && !required.contains(&engine);
    let needed: Option<TexEngine> =
        wrong_command.or_else(|| wrong_driver.and_then(engine_of_driver)).or_else(|| required_other.then(|| required[0]));
    let conflict = wrong_command.is_some() || wrong_driver.is_some() || required_other;

    let inside = match (&package_name, site.innermost()) {
        (Some(pkg), Some(file)) => {
            let at = site.line.map_or(String::new(), |l| format!(", line {l}"));
            format!(" (inside the package {pkg}: {}{at})", basename(file))
        }
        _ => String::new(),
    };

    if conflict && !options.is_empty() {
        // The project tells a package to use another engine's driver.
        let first = &options[0];
        set_location(d, &first.file, first.line, first.column, first.end_column);
        d.message = format!("{base}{inside}");
        let what = match (&site.undefined, wrong_command) {
            (Some(cs), Some(e)) => format!("{cs} exists only in {}", e.name()),
            _ => format!("that driver doesn't work with {}", engine.name()),
        };
        d.hint = Some(format!(
            "This project is compiled with {} ({}), but the option “{}” here makes {} use the driver for {}, and {what}, so TeX stops. Remove the option: packages pick the right driver for the engine by themselves.",
            engine.name(),
            build.engine_label,
            first.option,
            first.packages,
            driver_engine_name(&first.option),
        ));
        let mut fixes = vec![remove_options_fix(options, sources)];
        if let Some(other) = engine_of_driver(&first.option.to_lowercase()) {
            fixes.push(use_engine(other));
        }
        d.fixes = fixes;
        *options_explained = true;
        return;
    }

    if conflict {
        if let Some((loader, loaded)) = &package {
            locate_load(d, sources, loader, loaded);
        }
        d.message = format!("{base}{inside}");
        let who = match (&package_name, &site.undefined, wrong_command) {
            (_, Some(cs), Some(e)) if !in_package => format!("{cs} is a command of {}", e.name()),
            (Some(pkg), Some(cs), Some(e)) => format!("The package {pkg} ran {cs}, a command of {}", e.name()),
            (Some(pkg), _, _) => format!("The package {pkg} needs {}", needed.map_or("another TeX engine", TexEngine::name)),
            _ => format!("This needs {}", needed.map_or("another TeX engine", TexEngine::name)),
        };
        d.hint = Some(format!(
            "{who}, but this project is compiled with {} ({}). Remove the code that needs the other engine, or compile with an engine that has it.",
            engine.name(),
            build.engine_label
        ));
        if let Some(e) = needed {
            d.fixes = vec![use_engine(e)];
        }
        return;
    }

    if let Some((loader, loaded)) = &package {
        // Some other trouble inside a package: show where it's loaded.
        locate_load(d, sources, loader, loaded);
        d.message = format!("{base}{inside}");
        let pkg = package_name.as_deref().unwrap_or("package");
        let cmd = site.undefined.as_deref().map_or(String::new(), |cs| format!(" The command it misses is {cs}."));
        d.hint = Some(format!(
            "TeX stopped inside the package {pkg}, which is loaded here.{cmd} The package itself is rarely broken: check the options given to it here, whether a package loaded before it clashes with it (try loading it earlier or later), and whether another package it needs is missing."
        ));
        return;
    }

    // In the project's own text.
    let Some(cs) = &site.undefined else { return };
    if !d.message.contains(cs.as_str()) {
        d.message = d.message.replacen("Undefined control sequence", &format!("Undefined control sequence {cs}"), 1);
    }
    let name = &cs[1..];
    if let Some((_, pkg)) = COMMAND_PACKAGES.iter().find(|(c, _)| *c == name) {
        // Adding these would make it worse: natbib clashes with biblatex, and
        // fontspec stops pdfTeX ("requires either XeTeX or LuaTeX").
        if *pkg == "natbib" && sources.loads_package("biblatex") {
            d.hint = Some(format!(
                "{cs} comes from natbib, which can't be loaded together with biblatex. Load biblatex with its natbib option (\\usepackage[natbib]{{biblatex}}), or use biblatex's own \\parencite and \\textcite."
            ));
            return;
        }
        if *pkg == "fontspec" && build.engine == TexEngine::PdfTex {
            d.hint = Some(format!(
                "{cs} comes from fontspec, which only works with XeLaTeX or LuaLaTeX; this project is compiled with pdfLaTeX ({}). Compile with XeLaTeX, then add \\usepackage{{fontspec}}.",
                build.engine_label
            ));
            d.fixes = vec![use_engine(TexEngine::XeTex)];
            return;
        }
        if sources.loads_package(pkg) {
            d.hint = Some(format!(
                "{cs} comes from the package {pkg}, which is loaded, but not before this line, or with options that leave {cs} out. Check where and how {pkg} is loaded, and the spelling of {cs}."
            ));
        } else {
            d.hint = Some(format!(
                "{cs} comes from the package {pkg}, which isn't loaded. Add \\usepackage{{{pkg}}} to the preamble (or check the spelling)."
            ));
            d.fixes = vec![Fix::AddPackage { label: format!("Add \\usepackage{{{pkg}}}"), package: pkg.to_string() }];
        }
    } else {
        d.hint = Some(format!(
            "{cs} isn't defined. Check its spelling, or load the package that provides it with \\usepackage{{…}} in the preamble; for your own commands, define them with \\newcommand before using them."
        ));
    }
}

fn use_engine(e: TexEngine) -> Fix {
    let (engine, flavor, label) = e.setting();
    Fix::UseEngine { label: label.into(), engine: engine.into(), flavor: flavor.map(str::to_string) }
}

fn driver_engine_name(option: &str) -> &'static str {
    match option.to_lowercase().as_str() {
        "pdftex" => "pdfTeX",
        "xetex" => "XeTeX",
        "luatex" => "LuaTeX",
        "dvips" | "dvipdfm" | "dvipdfmx" | "dvisvgm" => "the DVI route (latex + dvips/dvipdfmx)",
        _ => "another TeX program",
    }
}

/// The log error a diagnostic is: same message start, and the same file and line where known.
fn matching_site(d: &Diagnostic, sites: &[ErrorSite], used: &[bool]) -> Option<usize> {
    let head = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).take(24).collect::<String>().to_lowercase();
    let dh = head(&d.message);
    let candidates: Vec<usize> = (0..sites.len())
        .filter(|&k| !used[k])
        .filter(|&k| {
            let sh = head(&sites[k].message);
            !sh.is_empty() && (dh.starts_with(&sh) || sh.starts_with(&dh))
        })
        .collect();
    let exact = candidates.iter().copied().find(|&k| {
        let s = &sites[k];
        let same_file = match (&d.file, s.innermost()) {
            (Some(f), Some(raw)) => basename(f) == basename(raw) || s.chain.last().and_then(|(_, p)| p.as_deref()) == Some(f.as_str()),
            _ => false,
        };
        same_file && (d.line.is_none() || s.line.is_none() || d.line == s.line)
    });
    exact.or_else(|| (d.file.is_none() && candidates.len() == 1).then(|| candidates[0]))
}

fn set_location(d: &mut Diagnostic, file: &str, line: u32, column: u32, end_column: u32) {
    d.file = Some(file.to_string());
    d.line = Some(line);
    d.column = Some(column);
    d.end_line = Some(line);
    d.end_column = Some(end_column);
}

/// Points `d` at the command in `loader` that loads `loaded` (`tikz.sty` → `\usepackage{tikz}`).
fn locate_load(d: &mut Diagnostic, sources: &mut Sources, loader: &str, loaded: &str) {
    let name = stem(loaded);
    let ext = loaded.rsplit_once('.').map_or("", |(_, e)| e);
    let commands: &[&str] = match ext {
        "sty" => &["\\usepackage", "\\RequirePackage", "\\RequirePackageWithOptions"],
        "cls" => &["\\documentclass", "\\LoadClass", "\\LoadClassWithOptions"],
        _ => &["\\input", "\\include", "\\InputIfFileExists", "\\subfile", "\\import"],
    };
    let Some(text) = sources.get(loader) else { return };
    let found = find_loaded_name(&text, commands, name).or_else(|| find_loaded_name(&text, commands, loaded));
    match found {
        Some((line, column, end_column)) => set_location(d, loader, line, column, end_column),
        None => {
            // Loaded indirectly (by a package of the project's): at least the right file.
            d.file = Some(loader.to_string());
            d.line = None;
        }
    }
}

/// A package's warning that names no line: point it at the package's `\usepackage`.
fn locate_package_message(d: &mut Diagnostic, sources: &mut Sources) {
    let Some(file) = d.file.clone() else { return };
    if d.line.is_some() || ["LaTeX", "Tectonic", "KernTeX", "BibTeX", "Biber", "latexmk"].contains(&d.source.as_str()) {
        return;
    }
    let pkg = d.source.clone();
    let Some(text) = sources.get(&file) else { return };
    let Some((line, column, end_column)) = find_loaded_name(&text, &["\\usepackage", "\\RequirePackage"], &pkg) else { return };
    set_location(d, &file, line, column, end_column);
    if d.message.contains("ignored with utf8 based engines") {
        if let Some(fix) = remove_package_fix(&file, &text, &pkg) {
            d.fixes.push(fix);
        }
    }
}

// ---------- Project sources ----------

/// Returns the text of a project file.
type ReadFile<'a> = dyn Fn(&str) -> Option<String> + 'a;

struct Sources<'a> {
    files: Vec<String>,
    cache: HashMap<String, Option<String>>,
    read: Box<ReadFile<'a>>,
}

/// A driver option in the project that doesn't fit the engine.
#[derive(Debug, Clone)]
struct DriverOption {
    file: String,
    line: u32,
    column: u32,
    end_column: u32,
    option: String,
    /// What it's given to, e.g. "graphicx" or "the document class".
    packages: String,
    /// Byte range of the item and of its list, for the fix.
    list: OptionList,
    item: usize,
}

impl<'a> Sources<'a> {
    fn new(build: &Build, read: impl Fn(&str) -> Option<String> + 'a) -> Self {
        let mut files: Vec<String> = build.trace.project_files.iter().filter(|f| is_source(f)).cloned().collect();
        if !files.iter().any(|f| f == build.main_file) {
            files.insert(0, build.main_file.to_string());
        }
        Sources { files, cache: HashMap::new(), read: Box::new(read) }
    }

    fn get(&mut self, file: &str) -> Option<String> {
        if !self.cache.contains_key(file) {
            let text = (self.read)(file);
            self.cache.insert(file.to_string(), text);
        }
        self.cache[file].clone()
    }

    /// Languages the project defines with `\lstdefinelanguage{name}`.
    fn defined_lst_languages(&mut self) -> Vec<String> {
        let mut out = vec![];
        for file in self.files.clone() {
            let Some(text) = self.get(&file) else { continue };
            let code = blank_comments(&text);
            let cmd = b"\\lstdefinelanguage";
            let mut from = 0;
            while let Some(at) = code[from..].windows(cmd.len()).position(|w| w == cmd).map(|p| p + from) {
                let mut j = skip_ws(&code, at + cmd.len());
                if let Some(dialect) = read_list(&code, j, b'[', b']') {
                    j = skip_ws(&code, dialect.close + 1);
                }
                if let Some(name) = read_list(&code, j, b'{', b'}') {
                    out.push(text[name.open + 1..name.close].trim().to_string());
                }
                from = at + cmd.len();
            }
        }
        out
    }

    fn loads_package(&mut self, pkg: &str) -> bool {
        let files = self.files.clone();
        files.iter().any(|f| {
            self.get(f)
                .is_some_and(|t| load_commands(&t).iter().any(|c| c.is_package && c.names.items.iter().any(|&(s, e)| &t[s..e] == pkg)))
        })
    }

    fn mismatched_driver_options(&mut self, engine: TexEngine) -> Vec<DriverOption> {
        let mut out = vec![];
        for file in self.files.clone() {
            let Some(text) = self.get(&file) else { continue };
            for cmd in load_commands(&text) {
                let Some(opts) = &cmd.options else { continue };
                for (k, &(s, e)) in opts.items.iter().enumerate() {
                    let option = &text[s..e];
                    let lower = option.to_lowercase();
                    if !DRIVERS.contains(&lower.as_str()) || engine.accepts_driver(&lower) {
                        continue;
                    }
                    let (line, column) = position(&text, s);
                    let names: Vec<&str> = cmd.names.items.iter().map(|&(a, b)| &text[a..b]).collect();
                    let packages = if cmd.is_package { names.join(", ") } else { "the document class (and the packages it loads)".into() };
                    out.push(DriverOption {
                        file: file.clone(),
                        line,
                        column,
                        end_column: column + utf16_len(option),
                        option: option.to_string(),
                        packages,
                        list: opts.clone(),
                        item: k,
                    });
                }
            }
        }
        out
    }
}

/// Files whose text TeX reads as code.
fn is_source(f: &str) -> bool {
    let ext = f.rsplit_once('.').map_or("", |(_, e)| e).to_lowercase();
    ["tex", "sty", "cls", "ltx", "def", "cfg", "clo"].contains(&ext.as_str())
}

/// One fix that removes all the given options (one undoable edit per file).
fn remove_options_fix(options: &[DriverOption], sources: &mut Sources) -> Fix {
    let mut edits = vec![];
    // Group by list: removing two items of one list must not leave a stray comma.
    let mut lists: Vec<(&str, &OptionList, Vec<usize>)> = vec![];
    for o in options {
        match lists.iter_mut().find(|(f, l, _)| *f == o.file && l.open == o.list.open) {
            Some((_, _, items)) => items.push(o.item),
            None => lists.push((&o.file, &o.list, vec![o.item])),
        }
    }
    for (file, list, items) in lists {
        let Some(text) = sources.get(file) else { continue };
        for (s, e) in removal_ranges(list, &items) {
            let (line, column) = position(&text, s);
            let (end_line, end_column) = position(&text, e);
            edits.push(TextEdit {
                file: file.to_string(),
                line,
                column,
                end_line,
                end_column,
                old: text[s..e].to_string(),
                new: String::new(),
            });
        }
    }
    let names: Vec<&str> = {
        let mut n: Vec<&str> = options.iter().map(|o| o.option.as_str()).collect();
        n.dedup();
        n
    };
    let label = if options.len() == 1 {
        format!("Remove the option “{}”", names[0])
    } else {
        format!("Remove the options {} ({} places)", names.iter().map(|n| format!("“{n}”")).collect::<Vec<_>>().join(", "), options.len())
    };
    Fix::Edit { label, edits }
}

/// Byte ranges to delete so that `remove` (item indices) leave the list well-formed.
fn removal_ranges(list: &OptionList, remove: &[usize]) -> Vec<(usize, usize)> {
    let n = list.items.len();
    if (0..n).all(|k| remove.contains(&k)) {
        // `[pdftex]` goes as a whole; a braced list (`\PassOptionsToPackage{pdftex}{…}`) is emptied.
        return vec![if list.bracket { (list.open, list.close + 1) } else { (list.open + 1, list.close) }];
    }
    // The trailing run of removed items goes with the comma before it.
    let mut first_trailing = n;
    while first_trailing > 0 && remove.contains(&(first_trailing - 1)) {
        first_trailing -= 1;
    }
    let mut ranges: Vec<(usize, usize)> = vec![];
    for &k in remove {
        if k < first_trailing {
            ranges.push((list.items[k].0, list.items[k + 1].0));
        }
    }
    if first_trailing < n {
        ranges.push((list.items[first_trailing - 1].1, list.items[n - 1].1));
    }
    ranges.sort();
    let mut merged: Vec<(usize, usize)> = vec![];
    for (s, e) in ranges {
        match merged.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    merged
}

/// Removes `\usepackage{pkg}` (the whole line when it holds nothing else), or just
/// `pkg` from a list of several packages.
fn remove_package_fix(file: &str, text: &str, pkg: &str) -> Option<Fix> {
    let cmd = load_commands(text).into_iter().find(|c| c.is_package && c.names.items.iter().any(|&(s, e)| &text[s..e] == pkg))?;
    let (mut s, mut e) = if cmd.names.items.len() == 1 {
        (cmd.start, cmd.names.close + 1)
    } else {
        let k = cmd.names.items.iter().position(|&(s, e)| &text[s..e] == pkg)?;
        removal_ranges(&cmd.names, &[k]).into_iter().next()?
    };
    if cmd.names.items.len() == 1 {
        let line_start = text[..s].rfind('\n').map_or(0, |p| p + 1);
        let line_end = text[e..].find('\n').map_or(text.len(), |p| e + p);
        let after = text[e..line_end].trim_start();
        if text[line_start..s].trim().is_empty() && (after.is_empty() || after.starts_with('%')) {
            s = line_start;
            e = if line_end < text.len() { line_end + 1 } else { line_end };
        }
    }
    let (line, column) = position(text, s);
    let (end_line, end_column) = position(text, e);
    Some(Fix::Edit {
        label: format!("Remove \\usepackage{{{pkg}}}"),
        edits: vec![TextEdit { file: file.into(), line, column, end_line, end_column, old: text[s..e].into(), new: String::new() }],
    })
}

// ---------- Reading load commands ----------

/// A `[…]` or `{…}` list: byte offsets of the brackets and of each trimmed item.
#[derive(Debug, Clone)]
struct OptionList {
    open: usize,
    close: usize,
    bracket: bool,
    items: Vec<(usize, usize)>,
}

#[derive(Debug, Clone)]
struct LoadCommand {
    start: usize,
    is_package: bool,
    options: Option<OptionList>,
    names: OptionList,
}

/// `\usepackage[opts]{names}`, `\documentclass[…]{…}`, `\PassOptionsToPackage{opts}{names}` …
/// outside comments.
fn load_commands(text: &str) -> Vec<LoadCommand> {
    let code = blank_comments(text);
    let mut out = vec![];
    let commands: &[(&str, bool, bool)] = &[
        // (name, options in braces, is a package)
        ("\\usepackage", false, true),
        ("\\RequirePackageWithOptions", false, true),
        ("\\RequirePackage", false, true),
        ("\\documentclass", false, false),
        ("\\LoadClassWithOptions", false, false),
        ("\\LoadClass", false, false),
        ("\\PassOptionsToPackage", true, true),
        ("\\PassOptionsToClass", true, false),
    ];
    let mut i = 0;
    while i < code.len() {
        if code[i] != b'\\' {
            i += 1;
            continue;
        }
        let Some(&(name, braced, is_package)) = commands
            .iter()
            .find(|(n, _, _)| code[i..].starts_with(n.as_bytes()) && !code.get(i + n.len()).is_some_and(|b| b.is_ascii_alphabetic()))
        else {
            i += 1;
            continue;
        };
        let start = i;
        let mut j = skip_ws(&code, i + name.len());
        let options = if braced {
            let l = read_list(&code, j, b'{', b'}');
            j = l.as_ref().map_or(j, |l| skip_ws(&code, l.close + 1));
            l
        } else if code.get(j) == Some(&b'[') {
            let l = read_list(&code, j, b'[', b']');
            j = l.as_ref().map_or(j, |l| skip_ws(&code, l.close + 1));
            l
        } else {
            None
        };
        if let Some(names) = read_list(&code, j, b'{', b'}') {
            i = names.close + 1;
            out.push(LoadCommand { start, is_package, options, names });
        } else {
            i += name.len();
        }
    }
    out
}

fn skip_ws(code: &[u8], mut i: usize) -> usize {
    while code.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
        i += 1;
    }
    i
}

/// The list opened at `at`, split at commas outside nested braces.
fn read_list(code: &[u8], at: usize, open: u8, close: u8) -> Option<OptionList> {
    if code.get(at) != Some(&open) {
        return None;
    }
    let mut depth = 0i32;
    let mut items = vec![];
    let mut item_start = at + 1;
    let mut i = at + 1;
    let push = |items: &mut Vec<(usize, usize)>, s: usize, e: usize| {
        let mut s = s;
        let mut e = e;
        while s < e && code[s].is_ascii_whitespace() {
            s += 1;
        }
        while e > s && code[e - 1].is_ascii_whitespace() {
            e -= 1;
        }
        if s < e {
            items.push((s, e));
        }
    };
    while i < code.len() {
        let b = code[i];
        if b == b'{' && !(open == b'{' && depth == 0 && i == at) {
            depth += 1;
        } else if b == b'}' && depth > 0 {
            depth -= 1;
        } else if depth == 0 && b == close {
            push(&mut items, item_start, i);
            return Some(OptionList { open: at, close: i, bracket: open == b'[', items });
        } else if depth == 0 && b == b',' {
            push(&mut items, item_start, i);
            item_start = i + 1;
        }
        i += 1;
    }
    None
}

/// The text with comments replaced by spaces; byte offsets stay the same.
fn blank_comments(text: &str) -> Vec<u8> {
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
    code
}

/// 1-based line and UTF-16 column of a byte offset.
fn position(text: &str, at: usize) -> (u32, u32) {
    let line_start = text[..at].rfind('\n').map_or(0, |p| p + 1);
    (text[..at].matches('\n').count() as u32 + 1, utf16_len(&text[line_start..at]) + 1)
}

fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn stem(file: &str) -> &str {
    let b = basename(file);
    b.rsplit_once('.').map_or(b, |(s, _)| s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::diagnostics::{merge_tex_log, parse_tectonic, trace_log};

    /// The log of a KIT thesis template: `\usepackage[pdftex]{graphicx}` in the
    /// class, compiled with Tectonic. TeX stops in pgf's pdfTeX driver.
    const LOG: &str = "**\n(thesis.tex\nLaTeX2e <2021-11-15> patch level 1\n(thesisclass.cls\nDocument Class: thesisclass \n(scrreprt.cls\n) (inputenc.sty\nPackage: inputenc 2021/02/14 v1.3d Input encoding file\n\n\nPackage inputenc Warning: inputenc package ignored with utf8 based engines.\n\n) (graphicx.sty\n(graphics.sty\nPackage graphics Info: Driver file: pdftex.def on input line 107.\n\n(pdftex.def\nFile: pdftex.def 2020/10/05 v1.2a Graphics/color driver for pdftex\n))\n) (tikz.sty (pgf.sty (pgfrcs.sty (pgfutil-common.tex\n (pgfutil-common-lists.tex)) (pgfutil-latex.def\n) (pgfrcs.code.tex (pgf.revision.tex)\n))\n (pgfcore.sty\n(pgfsys.sty (pgfsys.code.tex\n (pgfkeys.code.tex\n (pgfkeysfiltered.code.tex\n))\n(pgf.cfg\n)\nDriver file for pgf: pgfsys-pdftex.def\n (pgfsys-pdftex.def\nFile: pgfsys-pdftex.def 2021/05/15 v3.1.9a (3.1.9a)\n (pgfsys-common-pdf.def\n)\n! Undefined control sequence.\n\\pgf@sys@setuppdfresources@plain ->\\pdfobj \n                                           reserveobjnum \\edef \\pgf@sys@pdf@...\nl.385 \\pgfutil@setuppdfresources\n                                 % possibly call the above\nNo pages of output.\n";
    const CONSOLE: &str = "error: pgfsys-pdftex.def:385: Undefined control sequence\n";
    const CLASS: &str = "\\NeedsTeXFormat{LaTeX2e}\n\\LoadClass[11pt]{scrreprt}\n\\usepackage[T1]{fontenc}\n\\usepackage[utf8]{inputenc} % Input in ISO 8859-1 (Latin1)\n\\usepackage[pdftex]{graphicx}\n\\usepackage{tikz}\n\\usepackage[raiselinks=true,\n\tpdfborder={0 0 0.5},\n\tcolorlinks=false]{hyperref}\n";

    fn project(test: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("kerntex-causes-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for (name, text) in files {
            std::fs::write(root.join(name), text).unwrap();
        }
        root
    }

    fn run(root: &std::path::Path, console: &str, log: &str, engine: TexEngine, label: &str) -> Vec<Diagnostic> {
        let mut d = parse_tectonic(console);
        merge_tex_log(&mut d, log, Some(root));
        let trace = trace_log(log, Some(root));
        let build = Build { trace: &trace, engine, engine_label: label, main_file: "thesis.tex", shell_escape: false };
        explain(&mut d, &build, |f| std::fs::read_to_string(root.join(f)).ok());
        d
    }

    fn apply(text: &str, edits: &[TextEdit]) -> String {
        // Edits of one fix don't overlap; apply from the end.
        let mut out = text.to_string();
        let offset = |t: &str, line: u32, col: u32| {
            let start: usize = t.split_inclusive('\n').take(line as usize - 1).map(str::len).sum();
            let l = &t[start..];
            let mut units = 0;
            let mut byte = 0;
            for ch in l.chars() {
                if units + 1 >= col {
                    break;
                }
                units += ch.len_utf16() as u32;
                byte += ch.len_utf8();
            }
            start + byte
        };
        let mut sorted = edits.to_vec();
        sorted.sort_by_key(|e| std::cmp::Reverse((e.line, e.column)));
        for e in sorted {
            let s = offset(&out, e.line, e.column);
            let en = offset(&out, e.end_line, e.end_column);
            assert_eq!(&out[s..en], e.old);
            out.replace_range(s..en, &e.new);
        }
        out
    }

    #[test]
    fn driver_option_for_another_engine_is_found_and_fixed() {
        let root = project(
            "driver",
            &[("thesis.tex", "\\documentclass{thesisclass}\n\\begin{document}\nx\n\\end{document}\n"), ("thesisclass.cls", CLASS)],
        );
        let d = run(&root, CONSOLE, LOG, TexEngine::XeTex, "Tectonic");
        std::fs::remove_dir_all(&root).ok();
        let e = d.iter().find(|x| x.severity == Severity::Error).unwrap();
        assert!(e.message.starts_with("Undefined control sequence \\pdfobj"), "{}", e.message);
        assert!(e.message.contains("pgfsys-pdftex.def"), "{}", e.message);
        assert_eq!((e.file.as_deref(), e.line, e.column, e.end_column), (Some("thesisclass.cls"), Some(5), Some(13), Some(19)), "{e:#?}");
        let hint = e.hint.as_deref().unwrap();
        assert!(
            hint.contains("“pdftex”") && hint.contains("graphicx") && hint.contains("\\pdfobj") && !hint.contains("harmless"),
            "{hint}"
        );
        let Fix::Edit { edits, .. } = &e.fixes[0] else { panic!("{:?}", e.fixes) };
        assert_eq!(apply(CLASS, edits).lines().nth(4), Some("\\usepackage{graphicx}"));
        assert!(
            matches!(&e.fixes[1], Fix::UseEngine { engine, flavor, .. } if engine == "latexmk" && flavor.as_deref() == Some("pdflatex"))
        );
        // Explained once: no extra warning about the same option.
        assert!(!d.iter().any(|x| x.source == "KernTeX"), "{d:#?}");
    }

    #[test]
    fn package_warning_without_line_points_at_the_package() {
        let root = project("inputenc", &[("thesis.tex", "\\documentclass{thesisclass}\n"), ("thesisclass.cls", CLASS)]);
        // Tectonic's console doesn't report it; the log does, in the class file without a line.
        let mut d = vec![];
        let log = LOG;
        merge_tex_log(&mut d, log, Some(&root));
        let trace = trace_log(log, Some(&root));
        let build =
            Build { trace: &trace, engine: TexEngine::XeTex, engine_label: "Tectonic", main_file: "thesis.tex", shell_escape: false };
        explain(&mut d, &build, |f| std::fs::read_to_string(root.join(f)).ok());
        std::fs::remove_dir_all(&root).ok();
        let w = d.iter().find(|x| x.message.contains("inputenc package ignored")).unwrap_or_else(|| panic!("{d:#?}"));
        assert_eq!((w.file.as_deref(), w.line), (Some("thesisclass.cls"), Some(4)), "{w:#?}");
        let Fix::Edit { edits, .. } = &w.fixes[0] else { panic!() };
        assert!(!apply(CLASS, edits).contains("inputenc"));
        assert!(apply(CLASS, edits).contains("\\usepackage[T1]{fontenc}\n\\usepackage[pdftex]{graphicx}"));
    }

    #[test]
    fn error_inside_a_package_points_at_its_usepackage() {
        let log =
            "(main.tex (mypkgs.sty (foo.sty (foo-core.tex\n! Missing number, treated as zero.\n<to be read again> \nl.12 \\foo@setup\n";
        let root = project(
            "inside",
            &[
                ("main.tex", "\\documentclass{article}\n\\usepackage{mypkgs}\n"),
                ("mypkgs.sty", "\\RequirePackage{amsmath}\n\\RequirePackage[x=1]{foo}\n"),
            ],
        );
        let mut d = parse_tectonic("error: foo-core.tex:12: Missing number, treated as zero\n");
        let trace = trace_log(log, Some(&root));
        let build = Build { trace: &trace, engine: TexEngine::XeTex, engine_label: "Tectonic", main_file: "main.tex", shell_escape: false };
        explain(&mut d, &build, |f| std::fs::read_to_string(root.join(f)).ok());
        std::fs::remove_dir_all(&root).ok();
        assert_eq!((d[0].file.as_deref(), d[0].line, d[0].column), (Some("mypkgs.sty"), Some(2), Some(22)), "{:#?}", d[0]);
        assert!(d[0].message.contains("inside the package foo: foo-core.tex, line 12"), "{}", d[0].message);
        assert!(d[0].hint.as_deref().unwrap().contains("options"));
    }

    #[test]
    fn undefined_command_of_a_known_package_offers_to_load_it() {
        let log = "(main.tex\n! Undefined control sequence.\nl.3 \\includegraphics\n                    {x.png}\n";
        let root = project("addpkg", &[("main.tex", "\\documentclass{article}\n\\begin{document}\n\\includegraphics{x.png}\n")]);
        let mut d = parse_tectonic("error: main.tex:3: Undefined control sequence\n");
        let trace = trace_log(log, Some(&root));
        let build = Build { trace: &trace, engine: TexEngine::XeTex, engine_label: "Tectonic", main_file: "main.tex", shell_escape: false };
        explain(&mut d, &build, |f| std::fs::read_to_string(root.join(f)).ok());
        std::fs::remove_dir_all(&root).ok();
        assert!(d[0].message.starts_with("Undefined control sequence \\includegraphics"), "{}", d[0].message);
        assert!(matches!(&d[0].fixes[0], Fix::AddPackage { package, .. } if package == "graphicx"));
    }

    #[test]
    fn another_engines_primitive_in_the_document() {
        let log = "(main.tex\n! Undefined control sequence.\nl.2 \\pdfoutput\n              =1\n";
        let root = project("primitive", &[("main.tex", "\\documentclass{article}\n\\pdfoutput=1\n")]);
        let mut d = parse_tectonic("error: main.tex:2: Undefined control sequence\n");
        let trace = trace_log(log, Some(&root));
        let build = Build { trace: &trace, engine: TexEngine::XeTex, engine_label: "Tectonic", main_file: "main.tex", shell_escape: false };
        explain(&mut d, &build, |f| std::fs::read_to_string(root.join(f)).ok());
        std::fs::remove_dir_all(&root).ok();
        assert_eq!((d[0].file.as_deref(), d[0].line), (Some("main.tex"), Some(2)));
        assert!(d[0].hint.as_deref().unwrap().contains("\\pdfoutput is a command of pdfTeX"), "{:?}", d[0].hint);
        assert!(matches!(&d[0].fixes[0], Fix::UseEngine { flavor, .. } if flavor.as_deref() == Some("pdflatex")));
    }

    #[test]
    fn package_that_requires_another_engine() {
        let log = "(main.tex (fontspec.sty (fontspec-xetex.sty\n! Package fontspec Error: The fontspec package requires either XeTeX or LuaTeX.\n\nl.40 \\msg_fatal:nn {fontspec} {cannot-use-pdftex}\n";
        let root = project("requires", &[("main.tex", "\\documentclass{article}\n\\usepackage{fontspec}\n")]);
        let mut d =
            parse_tectonic("error: fontspec-xetex.sty:40: Package fontspec Error: The fontspec package requires either XeTeX or LuaTeX\n");
        let trace = trace_log(log, Some(&root));
        let build = Build {
            trace: &trace,
            engine: TexEngine::PdfTex,
            engine_label: "latexmk (pdfLaTeX)",
            main_file: "main.tex",
            shell_escape: false,
        };
        explain(&mut d, &build, |f| std::fs::read_to_string(root.join(f)).ok());
        std::fs::remove_dir_all(&root).ok();
        assert_eq!((d[0].file.as_deref(), d[0].line), (Some("main.tex"), Some(2)), "{:#?}", d[0]);
        assert!(matches!(&d[0].fixes[0], Fix::UseEngine { engine, .. } if engine == "tectonic"), "{:?}", d[0].fixes);
    }

    /// Runs a Tectonic build's console and log through the steps `compile` takes.
    fn pipeline(root: &std::path::Path, console: &str, log: &str) -> Vec<Diagnostic> {
        use crate::core::diagnostics::{locate_missing_files, mark_follow_ups, mark_foreign_files};
        let mut d = parse_tectonic(console);
        merge_tex_log(&mut d, log, Some(root));
        let trace = trace_log(log, Some(root));
        let build = Build { trace: &trace, engine: TexEngine::XeTex, engine_label: "Tectonic", main_file: "main.tex", shell_escape: false };
        explain(&mut d, &build, |f| std::fs::read_to_string(root.join(f)).ok());
        mark_foreign_files(&mut d, |f| root.join(f).is_file());
        mark_follow_ups(&mut d);
        locate_missing_files(&mut d, |f| std::fs::read_to_string(root.join(f)).ok());
        d
    }

    /// minted without shell escape, compiled with Tectonic 0.15 on Windows
    /// (testdata/tectonic-minted.*): one error on `\usepackage{minted}`, nothing else.
    #[test]
    fn minted_without_shell_escape_is_one_error_at_its_usepackage() {
        let tex = include_str!("testdata/tectonic-minted.tex");
        let root = project("minted", &[("main.tex", tex)]);
        let d = pipeline(&root, include_str!("testdata/tectonic-minted-console.txt"), include_str!("testdata/tectonic-minted.log"));
        std::fs::remove_dir_all(&root).ok();
        // Not `Shell escape disabled`, ifplatform's empty-looking warnings, the `nul`
        // probe or lineno.sty's Latin-1 byte.
        assert_eq!(d.len(), 1, "{d:#?}");
        let e = &d[0];
        assert_eq!(e.severity, Severity::Error);
        // TeX said line 4 (`\usepackage{bera}`): the error is minted's.
        assert_eq!((e.file.as_deref(), e.line, e.column, e.end_column), (Some("main.tex"), Some(3), Some(13), Some(19)), "{e:#?}");
        assert!(!e.message.contains("near"), "{}", e.message);
        let hint = e.hint.as_deref().unwrap();
        assert!(hint.contains("shell escape") && hint.contains("listings") && hint.contains("sandbox"), "{hint}");
        // Nothing uses minted here: the line goes, and xcolor is loaded already.
        let Fix::Edit { label, edits } = &e.fixes[0] else { panic!("{:?}", e.fixes) };
        assert_eq!(label, "Remove \\usepackage{minted}");
        // Git may check the file out with CRLF (Windows): the whole line goes either way.
        let eol = if tex.contains("\r\n") { "\r\n" } else { "\n" };
        assert_eq!(apply(tex, edits), tex.replace(&format!("\\usepackage{{minted}}{eol}"), ""));
        assert!(matches!(&e.fixes[1], Fix::AllowShellEscape { label } if label.contains("latexmk")), "{:?}", e.fixes);
    }

    /// minted's error as Tectonic reports it when TeX had read up to `line`: (console, log).
    fn minted_error(line: u32) -> (String, String) {
        let msg = "Package minted Error: You must invoke LaTeX with the -shell-escape flag.";
        (
            format!("error: main.tex:{line}: {msg}\n"),
            format!("(main.tex (minted.sty (shellesc.sty\n\nPackage shellesc Warning: Shell escape disabled on input line 73.\n\n))\nrunsystem(if not exist _minted-main mkdir _minted-main)...disabled.\n\n! {msg}\n\nl.{line} \\x\n"),
        )
    }

    #[test]
    fn minted_code_switches_to_listings() {
        let tex = "\\documentclass{article}\n\\usepackage{amsmath, minted}\n\\lstdefinelanguage{JSON}{morestring=[b]\"}\n\
            % \\setminted{} in a comment doesn't count\n\\usepackage{xcolor}\n\\begin{document}\n\
            \\begin{minted}[linenos, frame=lines]{python}\nprint(\"\\mintinline{x}\")\n\\end{minted}\n\
            Inline \\mintinline{json}|{\"a\": 1}| and \\inputminted{go}{main.go}.\n\\end{document}\n";
        let root = project("minted-switch", &[("main.tex", tex)]);
        let (console, log) = minted_error(3);
        let d = pipeline(&root, &console, &log);
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!((d[0].line, d[0].column), (Some(2), Some(22)), "{:#?}", d[0]);
        let Fix::Edit { label, edits } = &d[0].fixes[0] else { panic!("{:?}", d[0].fixes) };
        assert_eq!(label, "Switch from minted to listings");
        assert_eq!(
            apply(tex, edits),
            "\\documentclass{article}\n\\usepackage{amsmath}\n\\usepackage{listings}\n\
            \\lstset{basicstyle=\\ttfamily, columns=fullflexible, keepspaces=true}\n\\lstdefinelanguage{JSON}{morestring=[b]\"}\n\
            % \\setminted{} in a comment doesn't count\n\\usepackage{xcolor}\n\\begin{document}\n\
            \\begin{lstlisting}[language=Python, numbers=left, frame=lines]\nprint(\"\\mintinline{x}\")\n\\end{lstlisting}\n\
            Inline \\lstinline[language=JSON]|{\"a\": 1}| and \\lstinputlisting{main.go}.\n\\end{document}\n"
        );
    }

    #[test]
    fn minted_features_without_a_listings_counterpart_only_offer_shell_escape() {
        let tex = "\\documentclass{article}\n\\usepackage{minted}\n\\setminted{fontsize=\\small}\n\\begin{document}\n\\end{document}\n";
        let root = project("minted-blocked", &[("main.tex", tex)]);
        let (console, log) = minted_error(3);
        let d = pipeline(&root, &console, &log);
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].line, Some(2), "{:#?}", d[0]);
        assert!(matches!(&d[0].fixes[..], [Fix::AllowShellEscape { label }] if label.contains("latexmk")), "{:?}", d[0].fixes);
        assert!(d[0].hint.as_deref().unwrap().contains("\\setminted"), "{:?}", d[0].hint);
    }

    /// minted's error after a latexmk build: with shell escape off, and allowed.
    fn minted_with_latexmk(shell_escape: bool) -> Diagnostic {
        let tex = "\\documentclass{article}\n\\usepackage{minted}\n\\begin{document}\n\\end{document}\n";
        let root = project(&format!("minted-latexmk-{shell_escape}"), &[("main.tex", tex)]);
        let log = "(./main.tex (minted.sty)\n./main.tex:3: Package minted Error: You must invoke LaTeX with the -shell-escape flag.\n\nl.3 \\begin\n";
        let mut d = crate::core::diagnostics::parse_tex_log(log);
        let trace = trace_log(log, Some(&root));
        let build =
            Build { trace: &trace, engine: TexEngine::PdfTex, engine_label: "latexmk (pdfLaTeX)", main_file: "main.tex", shell_escape };
        explain(&mut d, &build, |f| std::fs::read_to_string(root.join(f)).ok());
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(d.len(), 1, "{d:#?}");
        d.remove(0)
    }

    #[test]
    fn minted_with_latexmk_offers_shell_escape_until_it_is_allowed() {
        let off = minted_with_latexmk(false);
        assert_eq!(off.line, Some(2), "{off:#?}");
        let hint = off.hint.as_deref().unwrap();
        assert!(!hint.contains("sandbox") && hint.contains("documents you trust"), "{hint}");
        assert!(
            matches!(&off.fixes[..], [Fix::Edit { .. }, Fix::AllowShellEscape { label }] if label == "Allow shell escape for this project"),
            "{:?}",
            off.fixes
        );
        // Allowed and still refused: no offer to allow it again.
        let on = minted_with_latexmk(true);
        assert!(on.fixes.is_empty(), "{on:#?}");
        assert!(on.hint.as_deref().unwrap().contains("latexmkrc"), "{on:#?}");
    }

    #[test]
    fn package_error_while_loading_points_at_that_package() {
        let tex = "\\documentclass{article}\n\\usepackage{foo}% loads\n\n% a comment\n\\usepackage{bar}\nx\n";
        let root = project("pkg-error", &[("main.tex", tex)]);
        let run = |line: u32| {
            let console = format!("error: main.tex:{line}: Package foo Error: Something is off.\n");
            let log = format!("(main.tex (foo.sty)\n! Package foo Error: Something is off.\n\nl.{line} \\usepackage\n");
            pipeline(&root, &console, &log)
        };
        // TeX's line is the next one with code after \usepackage{foo}, or its own.
        for line in [5, 2] {
            let d = run(line);
            assert_eq!((d[0].line, d[0].column, d[0].end_column), (Some(2), Some(13), Some(16)), "{line}: {:#?}", d[0]);
        }
        // Further down it's about something else: TeX's line stays.
        let d = run(6);
        assert_eq!((d[0].line, d[0].column), (Some(6), None), "{:#?}", d[0]);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn removal_keeps_lists_well_formed() {
        let text = "[a, pdftex, b]";
        let l = read_list(text.as_bytes(), 0, b'[', b']').unwrap();
        let cut = |remove: &[usize]| {
            let mut t = text.to_string();
            for (s, e) in removal_ranges(&l, remove).into_iter().rev() {
                t.replace_range(s..e, "");
            }
            t
        };
        assert_eq!(cut(&[1]), "[a, b]");
        assert_eq!(cut(&[0]), "[pdftex, b]");
        assert_eq!(cut(&[2]), "[a, pdftex]");
        assert_eq!(cut(&[1, 2]), "[a]");
        assert_eq!(cut(&[0, 1]), "[b]");
        assert_eq!(cut(&[0, 1, 2]), "");
    }

    #[test]
    fn drivers_and_commands_by_engine() {
        assert_eq!(driver_of_file("pgfsys-pdftex.def"), Some("pdftex"));
        assert_eq!(driver_of_file("/usr/share/texmf/hxetex.def"), Some("xetex"));
        assert_eq!(driver_of_file("pgfsys-common-pdf.def"), None);
        assert_eq!(driver_of_file("pdftex.sty"), None);
        assert_eq!(engine_of_command("\\pdfobj"), Some(TexEngine::PdfTex));
        assert_eq!(engine_of_command("\\directlua"), Some(TexEngine::LuaTex));
        assert_eq!(engine_of_command("\\pdf"), None);
        assert!(TexEngine::LuaTex.accepts_driver("pdftex") && !TexEngine::XeTex.accepts_driver("pdftex"));
    }
}
