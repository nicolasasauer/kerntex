//! SyncTeX: jumping between a spot in the PDF and the source line that made it.
//!
//! Both TeX engines write `<main>.synctex.gz` next to the PDF (`--synctex` /
//! `-synctex=1`). The file lists every box, glue, kern and math node the
//! engine shipped out, each tagged with the input file and line it came
//! from, plus its position on the page. This module reads that format
//! (see the `synctex` man page and `synctex_parser.c` in TeX Live) and
//! answers the two questions the editor asks:
//!
//! * forward  — "where in the PDF is `chapters/intro.tex`, line 12?"
//! * backward — "which source line made the spot (x, y) on page 3?"
//!
//! Positions are PDF big points (1/72 in) from the top-left corner of the
//! page, the same as a pdf.js viewport at scale 1 (before rotation).
//! File names in the SyncTeX file are absolute or relative to the folder the
//! engine ran in (the project root); they are mapped to project-relative
//! paths, and files outside the project (packages, classes) are ignored.

use super::error::{AppError, ErrorSource, Result};
use super::project::BUILD_DIR;
use flate2::read::GzDecoder;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Scaled points (TeX's unit) per PDF big point: 65536 · 72.27 / 72.
const SP_PER_BP: f64 = 65_781.76;

/// A rectangle on a PDF page, in big points from the page's top-left corner,
/// before the viewer applies the page's `/Rotate` (if any).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Where a source line ended up: a page (1-based) and the text lines on it
/// that came from that source line, top to bottom.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSpot {
    pub page: u32,
    pub boxes: Vec<PdfRect>,
    /// The line that was actually found: the requested one, or the nearest
    /// line of the same file that produced output (blank lines, comments
    /// and `\label`s produce none).
    pub line: u32,
}

/// A source position: project-relative path (forward slashes) and 1-based line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSpot {
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    VBox,
    HBox,
    /// Void boxes, rules: a rectangle without children.
    Block,
    /// Interword glue: the surest sign of text typeset from a source line.
    Glue,
    /// Kern, math and "current" records: a point on the baseline.
    Point,
}

impl Kind {
    fn is_leaf(self) -> bool {
        !matches!(self, Kind::VBox | Kind::HBox)
    }
}

#[derive(Debug, Clone)]
struct Node {
    kind: Kind,
    tag: u32,
    line: u32,
    /// Left edge and baseline, in big points.
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    depth: f64,
    /// Index of the enclosing box on the same page.
    parent: Option<usize>,
    /// Index into `Page::turned` if this node sits in a turned box.
    turn: Option<usize>,
}

impl Node {
    fn rect(&self) -> PdfRect {
        // Kerns may have a negative width (they move left).
        let (x, width) = if self.width < 0.0 { (self.x + self.width, -self.width) } else { (self.x, self.width) };
        PdfRect { x, y: self.y - self.height, width, height: self.height + self.depth }
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        let r = self.rect();
        x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height
    }

    /// Distance from (x, y) to this node's rectangle (0 inside).
    fn distance(&self, x: f64, y: f64) -> f64 {
        let r = self.rect();
        let dx = (r.x - x).max(0.0).max(x - (r.x + r.width));
        let dy = (r.y - y).max(0.0).max(y - (r.y + r.height));
        dx.hypot(dy)
    }

    /// Like `distance`, but a line beside the pointer beats one above or below it.
    fn margin_distance(&self, x: f64, y: f64) -> f64 {
        let r = self.rect();
        let dx = (r.x - x).max(0.0).max(x - (r.x + r.width));
        let dy = (r.y - y).max(0.0).max(y - (r.y + r.height));
        dy + dx * 0.1
    }
}

#[derive(Debug, Default)]
struct Page {
    number: u32,
    nodes: Vec<Node>,
    /// Boxes TeX turned by 90° (the `landscape` environment of lscape and
    /// pdflscape). SyncTeX records their contents as if they weren't turned,
    /// so those coordinates lie beside the page; `Turn` maps them back.
    turned: Vec<Turn>,
}

/// A box turned 90° counterclockwise around its reference point (left
/// edge, baseline), the way `\rotatebox{90}` turns it.
#[derive(Debug, Clone, Copy)]
struct Turn {
    /// The turned box.
    root: usize,
    x: f64,
    y: f64,
}

impl Turn {
    /// From SyncTeX's unturned coordinates to the page.
    fn rect(&self, r: PdfRect) -> PdfRect {
        PdfRect { x: self.x + r.y - self.y, y: self.y + self.x - r.x - r.width, width: r.height, height: r.width }
    }

    /// From the page to SyncTeX's unturned coordinates.
    fn point(&self, x: f64, y: f64) -> (f64, f64) {
        (self.x + self.y - y, x - self.x + self.y)
    }
}

impl Page {
    /// Where node `n` is on the page.
    fn rect(&self, n: &Node) -> PdfRect {
        match n.turn {
            Some(t) => self.turned[t].rect(n.rect()),
            None => n.rect(),
        }
    }

    /// Finds the boxes lscape turned and marks every node inside them.
    ///
    /// `landscape` typesets its contents in a box as wide as the text is
    /// high and as high as the text is wide, and turns it at the right edge
    /// of the text block. SyncTeX doesn't record the turn, so that box
    /// starts exactly where its enclosing text block ends and has the
    /// block's size with width and height swapped. Nothing else is laid
    /// out like that (margin notes start beyond the edge and keep their
    /// own size).
    fn find_turned(&mut self) {
        const EPS: f64 = 0.5;
        for i in 0..self.nodes.len() {
            let n = &self.nodes[i];
            if n.kind.is_leaf() || n.width <= 0.0 || self.nodes[i].turn.is_some() {
                continue;
            }
            if let Some(t) = n.parent.and_then(|p| self.nodes[p].turn) {
                self.nodes[i].turn = Some(t);
                continue;
            }
            // The text block: the nearest enclosing box with a size.
            let mut cur = n.parent;
            let block = loop {
                let Some(p) = cur else { break None };
                let b = &self.nodes[p];
                if b.width > 0.0 && b.height + b.depth > 0.0 {
                    break Some(b);
                }
                cur = b.parent;
            };
            let Some(b) = block else { continue };
            let turned = (n.x - (b.x + b.width)).abs() < EPS
                && (n.width - (b.height + b.depth)).abs() < EPS
                && (n.height + n.depth - b.width).abs() < EPS;
            if turned {
                self.turned.push(Turn { root: i, x: n.x, y: n.y });
                self.nodes[i].turn = Some(self.turned.len() - 1);
            }
        }
        // Leaves (and boxes skipped above) inherit their box's turn; parents
        // come before their children.
        for i in 0..self.nodes.len() {
            if self.nodes[i].turn.is_none() {
                self.nodes[i].turn = self.nodes[i].parent.and_then(|p| self.nodes[p].turn);
            }
        }
    }

    /// A point on the page in SyncTeX's coordinates.
    fn unturn(&self, x: f64, y: f64) -> (f64, f64) {
        for t in &self.turned {
            let r = t.rect(self.nodes[t.root].rect());
            if x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height {
                return t.point(x, y);
            }
        }
        (x, y)
    }
}

/// A parsed SyncTeX file.
#[derive(Debug, Default)]
pub struct SyncTex {
    /// Input tag → project-relative path (only files inside the project).
    files: HashMap<u32, String>,
    pages: Vec<Page>,
}

/// The SyncTeX file the last compile of `main_file` wrote, if any.
pub fn file_for(root: &Path, main_file: &str) -> Option<PathBuf> {
    let stem = Path::new(main_file).file_stem()?.to_string_lossy().into_owned();
    let out = root.join(BUILD_DIR).join("out");
    [format!("{stem}.synctex.gz"), format!("{stem}.synctex")].into_iter().map(|n| out.join(n)).find(|p| p.is_file())
}

/// Reads and parses the SyncTeX file of the last compile.
pub fn load(root: &Path, main_file: &str) -> Result<SyncTex> {
    let path = file_for(root, main_file).ok_or_else(missing)?;
    let text = read(&path)?;
    Ok(SyncTex::parse(&text, root))
}

pub(super) fn missing() -> AppError {
    AppError::new(ErrorSource::FileSystem, "No position data for this PDF yet")
        .code("synctexMissing")
        .hint("Compile the document once; KernTeX then knows which source line made which part of the PDF.")
}

fn read(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|e| AppError::io("read the SyncTeX file", path, e))?;
    let gz = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gz"));
    if !gz {
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    // Bytes, not a String: one file name in a legacy encoding mustn't make the whole file unreadable.
    let mut raw = Vec::new();
    GzDecoder::new(bytes.as_slice()).read_to_end(&mut raw).map_err(|e| {
        AppError::new(ErrorSource::FileSystem, "The SyncTeX file is damaged")
            .detail(format!("{}: {e}", path.display()))
            .hint("Compile again to rewrite it.")
    })?;
    Ok(String::from_utf8_lossy(&raw).into_owned())
}

/// Keeps the parsed file of the last lookup, so repeated jumps don't re-read
/// it; reloads when the engine rewrote it.
#[derive(Default)]
pub struct Cache {
    slot: Mutex<Option<Cached>>,
}

struct Cached {
    path: PathBuf,
    stamp: (SystemTime, u64),
    data: Arc<SyncTex>,
}

impl Cache {
    /// Source → PDF for the last build of `main_file`: SyncTeX for LaTeX, the
    /// kept document for Typst (see `typst_sync`).
    pub fn forward(&self, root: &Path, main_file: &str, file: &str, line: u32) -> Result<Option<PdfSpot>> {
        if super::typst_engine::is_typst(main_file) {
            return super::typst_sync::forward(root, main_file, file, line);
        }
        Ok(self.get(root, main_file)?.forward(file, line))
    }

    /// PDF → source for the last build of `main_file`; see [`Cache::forward`].
    pub fn backward(&self, root: &Path, main_file: &str, page: u32, x: f64, y: f64) -> Result<Option<SourceSpot>> {
        if super::typst_engine::is_typst(main_file) {
            return super::typst_sync::backward(root, main_file, page, x, y);
        }
        Ok(self.get(root, main_file)?.backward(page, x, y))
    }

    pub fn get(&self, root: &Path, main_file: &str) -> Result<Arc<SyncTex>> {
        let path = file_for(root, main_file).ok_or_else(missing)?;
        let meta = std::fs::metadata(&path).map_err(|e| AppError::io("read the SyncTeX file", &path, e))?;
        let stamp = (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len());
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = slot.as_ref().filter(|c| c.path == path && c.stamp == stamp) {
            return Ok(c.data.clone());
        }
        let data = Arc::new(SyncTex::parse(&read(&path)?, root));
        *slot = Some(Cached { path, stamp, data: data.clone() });
        Ok(data)
    }
}

/// Header values that scale the coordinates.
struct Scale {
    unit: f64,
    x_offset: f64,
    y_offset: f64,
}

impl Scale {
    fn x(&self, v: i64) -> f64 {
        (v as f64 * self.unit + self.x_offset) / SP_PER_BP
    }
    fn y(&self, v: i64) -> f64 {
        (v as f64 * self.unit + self.y_offset) / SP_PER_BP
    }
    fn len(&self, v: i64) -> f64 {
        v as f64 * self.unit / SP_PER_BP
    }
}

impl SyncTex {
    /// Parses the text of a SyncTeX file. `root` is the project folder (and
    /// the folder the engine ran in), used to map file names. Lines it
    /// doesn't understand are skipped, so a newer format degrades instead
    /// of failing.
    pub fn parse(text: &str, root: &Path) -> SyncTex {
        let mut out = SyncTex::default();
        let mut scale = Scale { unit: 1.0, x_offset: 0.0, y_offset: 0.0 };
        let mut magnification = 1000.0;
        let mut in_content = false;
        let mut page: Option<Page> = None;
        let mut stack: Vec<usize> = Vec::new();
        // TeX writes the real path of the folder it ran in.
        let real_root = std::fs::canonicalize(root).ok().filter(|r| r != root);

        for raw in text.lines() {
            let line = raw.trim_end_matches('\r');
            if let Some(rest) = line.strip_prefix("Input:") {
                if let Some((tag, name)) = rest.split_once(':') {
                    let rel = map_input(root, root, name).or_else(|| real_root.as_deref().and_then(|r| map_input(root, r, name)));
                    if let (Ok(tag), Some(rel)) = (tag.parse(), rel) {
                        out.files.insert(tag, rel);
                    }
                }
                continue;
            }
            if !in_content {
                if let Some(v) = line.strip_prefix("Unit:") {
                    scale.unit = v.trim().parse().unwrap_or(1.0);
                } else if let Some(v) = line.strip_prefix("Magnification:") {
                    magnification = v.trim().parse().unwrap_or(1000.0);
                } else if let Some(v) = line.strip_prefix("X Offset:") {
                    scale.x_offset = v.trim().parse().unwrap_or(0.0);
                } else if let Some(v) = line.strip_prefix("Y Offset:") {
                    scale.y_offset = v.trim().parse().unwrap_or(0.0);
                } else if line.starts_with("Content:") {
                    in_content = true;
                    if magnification > 0.0 {
                        scale.unit *= magnification / 1000.0;
                    }
                }
                continue;
            }
            if line.starts_with("Postamble:") {
                break;
            }
            let Some(first) = line.chars().next() else { continue };
            let rest = &line[first.len_utf8()..];
            match first {
                '{' => {
                    page = Some(Page { number: rest.trim().parse().unwrap_or(out.pages.len() as u32 + 1), ..Page::default() });
                    stack.clear();
                }
                '}' => {
                    if let Some(mut p) = page.take() {
                        p.find_turned();
                        out.pages.push(p);
                    }
                    stack.clear();
                }
                ']' | ')' => {
                    stack.pop();
                }
                '[' | '(' | 'v' | 'h' | 'r' | 'k' | 'g' | '$' | 'x' => {
                    let Some(p) = page.as_mut() else { continue };
                    let Some(rec) = Record::parse(rest) else { continue };
                    let kind = match first {
                        '[' => Kind::VBox,
                        '(' => Kind::HBox,
                        'v' | 'h' | 'r' => Kind::Block,
                        'g' => Kind::Glue,
                        _ => Kind::Point,
                    };
                    // Kerns carry only a width; boxes and rules width, height and depth.
                    let [w, h, d] = rec.size;
                    p.nodes.push(Node {
                        kind,
                        tag: rec.tag,
                        line: rec.line,
                        x: scale.x(rec.x),
                        y: scale.y(rec.y),
                        width: scale.len(w),
                        height: scale.len(h),
                        depth: scale.len(d),
                        parent: stack.last().copied(),
                        turn: None,
                    });
                    if matches!(first, '[' | '(') {
                        stack.push(p.nodes.len() - 1);
                    }
                }
                _ => {} // `!` byte offsets, forms (`<`, `>`, `f`) and future records
            }
        }
        if let Some(mut p) = page.take() {
            p.find_turned();
            out.pages.push(p);
        }
        out
    }

    /// Project files this SyncTeX file knows about.
    pub fn files(&self) -> BTreeSet<&str> {
        self.files.values().map(String::as_str).collect()
    }

    /// Where `line` of `file` (project-relative) was typeset. Lines that
    /// produced no output (blank lines, comments) snap to the nearest line
    /// that did, preferring the one below.
    pub fn forward(&self, file: &str, line: u32) -> Option<PdfSpot> {
        let tags: Vec<u32> = self.files.iter().filter(|(_, f)| same_path(f, file)).map(|(t, _)| *t).collect();
        if tags.is_empty() {
            return None;
        }
        let lines: BTreeSet<u32> =
            self.pages.iter().flat_map(|p| &p.nodes).filter(|n| n.line > 0 && tags.contains(&n.tag)).map(|n| n.line).collect();
        let found = nearest(&lines, line)?;

        // A page that TeX ships out while it reads this line tags its header,
        // footer and outer boxes with it, so the first page with a hit can be
        // the wrong one. The page where the line was typeset has the most
        // interword glue from it, then the most other placed nodes (records
        // at the page origin are placeholders); ties go to the earlier page.
        fn hits_on<'a>(page: &'a Page, tags: &[u32], line: u32) -> Vec<&'a Node> {
            page.nodes.iter().filter(|n| n.line == line && tags.contains(&n.tag)).collect()
        }
        let placed = |n: &Node| n.kind.is_leaf() && n.x > 0.0 && n.y > 0.0;
        let score = |hits: &[&Node]| {
            let glue = hits.iter().filter(|n| placed(n) && n.kind == Kind::Glue).count();
            (glue, hits.iter().filter(|n| placed(n)).count())
        };
        let best = self.pages.iter().map(|p| (p, hits_on(p, &tags, found))).filter(|(_, h)| !h.is_empty()).fold(
            None::<(&Page, Vec<&Node>)>,
            |best, (p, h)| match best {
                Some((bp, bh)) if score(&bh) >= score(&h) => Some((bp, bh)),
                _ => Some((p, h)),
            },
        );

        if let Some((page, hits)) = best {
            // Highlight whole text lines: the outermost horizontal box around
            // each hit. A vertical box would be a whole paragraph or page.
            // A paragraph's last line carries the line that ended it (the
            // next `\section`, say) in the box itself and in the glue that
            // fills its right end. Lines whose hits are only that aren't
            // this line's text; drop them when there is a better one.
            let mut boxes: Vec<(PdfRect, bool)> = Vec::new();
            for n in &hits {
                let (rect, text) = match line_box(page, n) {
                    Some(b) => {
                        let r = b.rect();
                        (page.rect(b), n.kind.is_leaf() && n.x < r.x + r.width - 0.5)
                    }
                    None if n.kind == Kind::VBox => continue,
                    None => (page.rect(n), true),
                };
                match boxes.iter_mut().find(|(b, _)| close(b, &rect)) {
                    Some((_, t)) => *t |= text,
                    None => boxes.push((rect, text)),
                }
            }
            if boxes.iter().any(|(_, text)| *text) {
                boxes.retain(|(_, text)| *text);
            }
            let mut boxes: Vec<PdfRect> = boxes.into_iter().map(|(b, _)| b).collect();
            if boxes.is_empty() {
                // Only vertical boxes (e.g. a float): use them after all.
                boxes = hits.iter().map(|n| page.rect(n)).collect();
            }
            // Empty placeholder boxes (header, footer) only if there is nothing else.
            if boxes.iter().any(|b| b.width > 0.0 && b.height > 0.0) {
                boxes.retain(|b| b.width > 0.0 && b.height > 0.0);
            }
            boxes.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
            return Some(PdfSpot { page: page.number, boxes, line: found });
        }
        None
    }

    /// The source line behind the point (x, y) on `page` (1-based).
    pub fn backward(&self, page: u32, x: f64, y: f64) -> Option<SourceSpot> {
        let page = self.pages.iter().find(|p| p.number == page)?;
        let (x, y) = page.unturn(x, y);
        let known = |n: &Node| n.line > 0 && self.files.contains_key(&n.tag);

        // The text line under the pointer: the smallest horizontal box
        // containing it, else the nearest one (a click in the margin, where
        // the vertical distance matters most). Empty boxes are placeholders
        // (header, footer) and never what was clicked.
        let boxes = page.nodes.iter().enumerate().filter(|(_, n)| n.kind == Kind::HBox && area(n) > 0.0);
        let target = boxes
            .clone()
            .filter(|(_, n)| n.contains(x, y))
            .min_by(|(_, a), (_, b)| area(a).total_cmp(&area(b)))
            .or_else(|| boxes.min_by(|(_, a), (_, b)| a.margin_distance(x, y).total_cmp(&b.margin_distance(x, y))))
            .map(|(i, _)| i);

        let best = match target {
            Some(t) => {
                // Inside that line, the node nearest to the pointer: glue and
                // kerns sit between words and carry the line they came from.
                let line_root = line_box_index(page, t);
                // Boxes would win with distance 0 for every point inside them.
                let inside = page.nodes.iter().enumerate().filter(|(i, n)| known(n) && n.kind.is_leaf() && is_within(page, *i, line_root));
                inside.min_by(|(_, a), (_, b)| a.distance(x, y).total_cmp(&b.distance(x, y))).map(|(_, n)| n).or_else(|| {
                    let n = &page.nodes[t];
                    known(n).then_some(n)
                })
            }
            None => None,
        };
        let node = best.or_else(|| {
            page.nodes.iter().filter(|n| known(n) && n.kind != Kind::VBox).min_by(|a, b| a.distance(x, y).total_cmp(&b.distance(x, y)))
        })?;
        Some(SourceSpot { file: self.files[&node.tag].clone(), line: node.line })
    }
}

/// Fields of a record: `tag,line[,column]:x,y[:W[,H,D]]`.
struct Record {
    tag: u32,
    line: u32,
    x: i64,
    y: i64,
    size: [i64; 3],
}

impl Record {
    fn parse(s: &str) -> Option<Record> {
        let mut parts = s.split(':');
        let mut link = parts.next()?.split(',');
        let tag = link.next()?.trim().parse().ok()?;
        let line = link.next()?.trim().parse::<i64>().ok()?.max(0) as u32;
        let mut pos = parts.next()?.split(',');
        let x = pos.next()?.trim().parse().ok()?;
        let y = pos.next()?.trim().parse().ok()?;
        let mut size = [0; 3];
        if let Some(dims) = parts.next() {
            for (slot, v) in size.iter_mut().zip(dims.split(',')) {
                *slot = v.trim().parse().unwrap_or(0);
            }
        }
        Some(Record { tag, line, x, y, size })
    }
}

/// The outermost horizontal box around node `n` that sits directly in a
/// vertical list: one typeset text line.
fn line_box<'a>(page: &'a Page, n: &'a Node) -> Option<&'a Node> {
    let mut best = (n.kind == Kind::HBox).then_some(n);
    let mut cur = n.parent;
    while let Some(i) = cur {
        let p = &page.nodes[i];
        if p.kind != Kind::HBox {
            break;
        }
        best = Some(p);
        cur = p.parent;
    }
    best
}

fn line_box_index(page: &Page, i: usize) -> usize {
    let mut best = i;
    let mut cur = page.nodes[i].parent;
    while let Some(p) = cur {
        if page.nodes[p].kind != Kind::HBox {
            break;
        }
        best = p;
        cur = page.nodes[p].parent;
    }
    best
}

/// True if node `i` is `ancestor` or lies inside it.
fn is_within(page: &Page, i: usize, ancestor: usize) -> bool {
    let mut cur = Some(i);
    while let Some(c) = cur {
        if c == ancestor {
            return true;
        }
        cur = page.nodes[c].parent;
    }
    false
}

fn area(n: &Node) -> f64 {
    let r = n.rect();
    r.width * r.height
}

fn close(a: &PdfRect, b: &PdfRect) -> bool {
    (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01 && (a.width - b.width).abs() < 0.01 && (a.height - b.height).abs() < 0.01
}

/// `line` if present, else the nearest one (ties go to the line below).
pub(super) fn nearest(lines: &BTreeSet<u32>, line: u32) -> Option<u32> {
    let below = lines.range(line..).next().copied();
    let above = lines.range(..line).next_back().copied();
    match (above, below) {
        (Some(a), Some(b)) => Some(if line - a < b - line { a } else { b }),
        (a, b) => b.or(a),
    }
}

pub(super) fn same_path(a: &str, b: &str) -> bool {
    a == b || (cfg!(windows) && a.eq_ignore_ascii_case(b))
}

/// Maps a file name from the SyncTeX file to a project-relative path, or
/// `None` for files outside the project (and the empty names Tectonic
/// writes for files from its bundle). Works on the text of the path, so
/// Windows names are handled the same on every OS (tests run on both).
///
/// `written_root` is the project folder as the engine may have written it:
/// `root` itself, or its real path when `root` goes through a symbolic link
/// (on macOS the temporary folder `/var/…` is `/private/var/…`).
fn map_input(root: &Path, written_root: &Path, name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let root_text = written_root.to_string_lossy();
    let windows = is_windows_path(&root_text) || is_windows_path(name);
    let root_parts = normalize(&root_text)?;
    let parts = if is_absolute(name) {
        normalize(name)?
    } else {
        // Relative to the folder the engine ran in: the project root.
        let mut joined = root_parts.clone();
        for p in split(name) {
            match p {
                "." => {}
                ".." => {
                    joined.pop()?;
                }
                p => joined.push(p.to_string()),
            }
        }
        joined
    };
    if parts.len() <= root_parts.len() {
        return None;
    }
    let eq = |a: &String, b: &String| if windows { a.eq_ignore_ascii_case(b) } else { a == b };
    if !root_parts.iter().zip(&parts).all(|(a, b)| eq(a, b)) {
        return None;
    }
    // pdfLaTeX lists the .aux files it reads from the build folder; nothing to jump to.
    if parts[root_parts.len()] == BUILD_DIR {
        return None;
    }
    let rel = parts[root_parts.len()..].join("/");
    // The same gate every other path from outside goes through.
    super::project::resolve(root, &rel).ok()?;
    Some(rel)
}

fn is_windows_path(s: &str) -> bool {
    s.contains('\\') || s.as_bytes().get(1) == Some(&b':')
}

fn is_absolute(s: &str) -> bool {
    let b = s.as_bytes();
    s.starts_with('/') || s.starts_with('\\') || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
}

fn split(s: &str) -> impl Iterator<Item = &str> {
    s.split(['/', '\\']).filter(|p| !p.is_empty())
}

/// Components of an absolute path with `.` and `..` resolved; the verbatim
/// prefix `\\?\` is dropped so it compares equal to the plain form.
fn normalize(s: &str) -> Option<Vec<String>> {
    let s = s.strip_prefix(r"\\?\").unwrap_or(s);
    let mut out: Vec<String> = Vec::new();
    for p in split(s) {
        match p {
            "." => {}
            ".." => {
                out.pop()?;
            }
            p => out.push(p.to_string()),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real output of Tectonic for the welcome project (the user folder in
    /// the paths was replaced by `C:\Projects`).
    const WELCOME: &[u8] = include_bytes!("testdata/synctex/welcome-tectonic.synctex.gz");
    /// Tectonic, a main file with `\input{chapters/intro}` (written by
    /// TeX with a mixed separator: `…\KernTeX Testing\chapters/intro.tex`).
    const INPUT: &[u8] = include_bytes!("testdata/synctex/input-tectonic.synctex.gz");

    fn gunzip(b: &[u8]) -> String {
        let mut s = String::new();
        GzDecoder::new(b).read_to_string(&mut s).unwrap();
        s
    }

    fn welcome() -> SyncTex {
        SyncTex::parse(&gunzip(WELCOME), Path::new(r"C:\Projects\Welcome to KernTeX"))
    }

    fn input() -> SyncTex {
        SyncTex::parse(&gunzip(INPUT), Path::new(r"C:\Projects\KernTeX Testing"))
    }

    // Real output of latexmk 4.76 + pdfLaTeX (TeX Live 2021, Ubuntu 22.04 in
    // CI), run the way KernTeX runs it: in the project folder with
    // `-outdir=<project>/.kerntex/out`. pdfLaTeX writes `<root>/./file.tex`.
    const WELCOME_LATEXMK: &[u8] = include_bytes!("testdata/synctex/welcome-latexmk.synctex.gz");
    /// Sources in `testdata/synctex/include-project/`: `\input` and `\include` from `chapters/`.
    const INCLUDE_LATEXMK: &[u8] = include_bytes!("testdata/synctex/include-latexmk.synctex.gz");

    fn welcome_latexmk() -> SyncTex {
        SyncTex::parse(&gunzip(WELCOME_LATEXMK), Path::new("/tmp/synctex/welcome"))
    }

    fn include_latexmk() -> SyncTex {
        SyncTex::parse(&gunzip(INCLUDE_LATEXMK), Path::new("/tmp/synctex/include"))
    }

    /// Jumps to `line` and back again from the middle of the first highlighted box.
    fn round_trip(s: &SyncTex, file: &str, line: u32) -> (PdfSpot, SourceSpot) {
        let spot = s.forward(file, line).unwrap_or_else(|| panic!("{file}:{line} not found"));
        let b = spot.boxes[0];
        let back = s.backward(spot.page, b.x + b.width / 2.0, b.y + b.height / 2.0).unwrap();
        (spot, back)
    }

    /// Line number of the first source line containing `needle`.
    fn line_of(src: &str, needle: &str) -> u32 {
        src.lines().position(|l| l.contains(needle)).unwrap() as u32 + 1
    }

    #[test]
    fn reads_pages_and_maps_only_project_files() {
        let s = welcome();
        assert!(s.pages.len() >= 3, "pages: {}", s.pages.len());
        assert_eq!(s.pages[0].number, 1);
        // Tectonic lists bundle files (article.cls …) with empty names.
        assert_eq!(s.files().into_iter().collect::<Vec<_>>(), vec!["main.tex"]);
    }

    #[test]
    fn forward_finds_the_section_heading_on_page_one() {
        let s = welcome();
        let src = include_str!("../../templates/welcome/main.tex");
        let line = line_of(src, r"\section{Structure}");
        let spot = s.forward("main.tex", line).expect("heading found");
        assert_eq!(spot.page, 1);
        assert_eq!(spot.line, line);
        let b = spot.boxes[0];
        // On an A4 page (595 × 842 bp), inside the 2.5 cm margins.
        assert!(b.x > 60.0 && b.x + b.width < 540.0, "{b:?}");
        assert!(b.y > 60.0 && b.y + b.height < 800.0, "{b:?}");
        assert!(b.height > 5.0 && b.width > 50.0, "{b:?}");
    }

    #[test]
    fn forward_snaps_blank_lines_to_the_next_line_with_output() {
        let s = welcome();
        let src = include_str!("../../templates/welcome/main.tex");
        let heading = line_of(src, r"\section{Structure}");
        let blank = heading - 1;
        assert!(src.lines().nth(blank as usize - 1).unwrap().trim().is_empty());
        assert_eq!(s.forward("main.tex", blank).unwrap().line, heading);
    }

    #[test]
    fn backward_inverts_forward() {
        let s = welcome();
        let src = include_str!("../../templates/welcome/main.tex");
        for needle in [r"\section{Structure}", r"\section{Formatting}", r"\section{Lists}", r"\section{Mathematics}"] {
            let line = line_of(src, needle);
            let spot = s.forward("main.tex", line).unwrap();
            let b = spot.boxes[0];
            let back = s.backward(spot.page, b.x + b.width / 2.0, b.y + b.height / 2.0).unwrap();
            assert_eq!(back.file, "main.tex");
            assert!(back.line.abs_diff(line) <= 1, "{needle}: went to {line}, came back to {}", back.line);
        }
    }

    #[test]
    fn backward_in_the_margin_takes_the_nearest_line() {
        let s = welcome();
        let src = include_str!("../../templates/welcome/main.tex");
        let line = line_of(src, r"\section{Formatting}");
        let spot = s.forward("main.tex", line).unwrap();
        let b = spot.boxes[0];
        let back = s.backward(spot.page, 10.0, b.y + b.height / 2.0).unwrap();
        assert!(back.line.abs_diff(line) <= 2, "got {}", back.line);
    }

    #[test]
    fn included_files_work_in_both_directions() {
        let s = input();
        assert!(s.files().contains("chapters/intro.tex"), "{:?}", s.files());
        // chapters/intro.tex, line 1: \section{Einleitung}
        let spot = s.forward("chapters/intro.tex", 1).expect("included file found");
        let b = spot.boxes[0];
        let back = s.backward(spot.page, b.x + b.width / 2.0, b.y + b.height / 2.0).unwrap();
        assert_eq!(back, SourceSpot { file: "chapters/intro.tex".into(), line: 1 });
        // And main.tex after the \input still maps to main.tex.
        let main = s.forward("main.tex", 12).expect(r"\section{Formeln}");
        let b = main.boxes[0];
        assert_eq!(s.backward(main.page, b.x + b.width / 2.0, b.y + b.height / 2.0).unwrap().file, "main.tex");
    }

    #[test]
    fn latexmk_welcome_round_trips_every_section() {
        let s = welcome_latexmk();
        // Classes, packages and the .aux files in the build folder are left out.
        assert_eq!(s.files().into_iter().collect::<Vec<_>>(), vec!["main.tex"]);
        let src = include_str!("../../templates/welcome/main.tex");
        let mut last_page = 0;
        for (i, l) in src.lines().enumerate().filter(|(_, l)| l.starts_with(r"\section{")) {
            let line = i as u32 + 1;
            let (spot, back) = round_trip(&s, "main.tex", line);
            assert_eq!(spot.line, line, "{l}");
            assert!(spot.page >= last_page, "{l} on page {} after page {last_page}", spot.page);
            last_page = spot.page;
            assert_eq!(back.file, "main.tex");
            assert!(back.line.abs_diff(line) <= 1, "{l}: went to {line}, came back to {}", back.line);
        }
        assert!(last_page >= 3, "the tour spans several pages");
    }

    #[test]
    fn latexmk_input_and_include_from_a_subfolder() {
        let s = include_latexmk();
        let files: Vec<&str> = s.files().into_iter().collect();
        assert_eq!(files, vec!["chapters/appendix.tex", "chapters/intro.tex", "main.tex"]);

        let main = include_str!("testdata/synctex/include-project/main.tex");
        let intro = include_str!("testdata/synctex/include-project/chapters/intro.tex");
        let appendix = include_str!("testdata/synctex/include-project/chapters/appendix.tex");
        let cases = [
            ("main.tex", line_of(main, r"\section{Main}")),
            ("chapters/intro.tex", line_of(intro, r"\section{Intro}")),
            ("chapters/intro.tex", line_of(intro, "Second line of the intro.")),
            ("main.tex", line_of(main, "after the input.")),
            ("chapters/appendix.tex", line_of(appendix, r"\section{Appendix}")),
        ];
        for (file, line) in cases {
            let (_, back) = round_trip(&s, file, line);
            assert_eq!(back.file, file, "{file}:{line}");
            assert!(back.line.abs_diff(line) <= 1, "{file}: went to {line}, came back to {}", back.line);
        }
        // \include starts a new page; \input doesn't.
        let p = |file: &str, line| s.forward(file, line).unwrap().page;
        assert_eq!(p("main.tex", 3), p("chapters/intro.tex", 1));
        assert!(p("chapters/appendix.tex", 1) > p("chapters/intro.tex", 1));
    }

    /// Sources in `testdata/synctex/landscape-project/`: a `pdflscape`
    /// landscape page between two portrait pages, and a margin note.
    /// Made like the fixtures above, with latexmk 4.83 + pdfLaTeX (TeX Live 2023).
    const LANDSCAPE_LATEXMK: &[u8] = include_bytes!("testdata/synctex/landscape-latexmk.synctex.gz");

    fn landscape_latexmk() -> SyncTex {
        SyncTex::parse(&gunzip(LANDSCAPE_LATEXMK), Path::new("/tmp/synctex/landscape"))
    }

    fn contains(b: &PdfRect, x: f64, y: f64) -> bool {
        x >= b.x && x <= b.x + b.width && y >= b.y && y <= b.y + b.height
    }

    #[test]
    fn turn_maps_rectangles_and_points_back_and_forth() {
        let t = Turn { root: 0, x: 400.0, y: 600.0 };
        // A line 200 bp long, 10 high, starting at the turn's reference point.
        let r = t.rect(PdfRect { x: 400.0, y: 590.0, width: 200.0, height: 10.0 });
        assert_eq!(r, PdfRect { x: 390.0, y: 400.0, width: 10.0, height: 200.0 });
        for (x, y) in [(395.0, 450.0), (390.0, 400.0), (400.0, 600.0)] {
            let (ux, uy) = t.point(x, y);
            let back = t.rect(PdfRect { x: ux, y: uy, width: 0.0, height: 0.0 });
            assert!((back.x - x).abs() < 1e-9 && (back.y - y).abs() < 1e-9, "({x}, {y}) → ({ux}, {uy}) → {back:?}");
        }
    }

    /// Positions are where pdf.js finds the text in the PDF latexmk wrote,
    /// in big points from the top-left corner of the unrotated page (the
    /// landscape page carries `/Rotate 90`; the viewer turns it).
    #[test]
    fn landscape_pages_map_to_where_the_text_is() {
        let s = landscape_latexmk();
        assert!(s.pages[0].turned.is_empty(), "a margin note is not a turned box");
        assert_eq!(s.pages[1].turned.len(), 1);
        assert!(s.pages[2].turned.is_empty());

        // (line, page, where its first glyph starts on the baseline)
        let cases = [(5, 1, (133.8, 156.6)), (9, 2, (165.6, 672.7)), (11, 2, (177.5, 657.8)), (15, 3, (133.8, 156.6))];
        for (line, page, (gx, gy)) in cases {
            let spot = s.forward("main.tex", line).unwrap();
            assert_eq!((spot.page, spot.line), (page, line));
            let b = spot.boxes[0];
            assert!(b.x >= 0.0 && b.y >= 0.0 && b.x + b.width <= 612.0 && b.y + b.height <= 792.0, "line {line} off the page: {b:?}");
            if page == 2 {
                // Turned text runs upwards: a tall, narrow box; the glyph's
                // baseline crosses it, and the line starts below the glyph
                // (paragraph indent) or at it.
                assert!(b.height > 5.0 * b.width, "line {line}: {b:?}");
                assert!(gx > b.x && gx < b.x + b.width, "line {line}: {b:?}");
                assert!(gy <= b.y + b.height + 0.5 && gy > b.y + b.height - 20.0, "line {line}: {b:?}");
            } else {
                assert!(contains(&b, gx + 5.0, gy - 2.0), "line {line}: {b:?}");
            }
            let back = s.backward(page, b.x + b.width / 2.0, b.y + b.height / 2.0).unwrap();
            assert_eq!(back, SourceSpot { file: "main.tex".into(), line }, "round trip of line {line}");
        }

        // A click on the glyph that pdf.js found goes to its line.
        assert_eq!(s.backward(2, 165.6 - 3.0, 672.7 - 40.0).unwrap().line, 9);
        assert_eq!(s.backward(2, 177.5 - 3.0, 657.8 - 40.0).unwrap().line, 11);
        // The heading on the landscape page.
        let h = s.forward("main.tex", 8).unwrap();
        assert!(contains(&h.boxes[0], 143.7 - 3.0, 648.5 - 10.0), "{:?}", h.boxes);
    }

    /// A project opened through a symbolic link: TeX writes the real path.
    #[cfg(unix)]
    #[test]
    fn maps_the_real_path_of_a_linked_project() {
        let base = std::env::temp_dir().join(format!("kerntex-synctex-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let real = base.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let real = std::fs::canonicalize(&real).unwrap();
        let link = base.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let text = format!("SyncTeX Version:1\nInput:1:{}/./main.tex\nInput:2:/usr/share/texmf/article.cls\n", real.display());
        let s = SyncTex::parse(&text, &link);
        assert_eq!(s.files().into_iter().collect::<Vec<_>>(), vec!["main.tex"]);
        std::fs::remove_dir_all(base).ok();
    }

    #[test]
    fn unknown_files_and_pages_give_nothing() {
        let s = welcome();
        assert_eq!(s.forward("nope.tex", 1), None);
        assert_eq!(s.backward(999, 100.0, 100.0), None);
    }

    #[test]
    fn maps_paths_like_tex_writes_them() {
        let unix = Path::new("/home/ada/thesis");
        assert_eq!(map_input(unix, unix, "/home/ada/thesis/main.tex").as_deref(), Some("main.tex"));
        assert_eq!(map_input(unix, unix, "/home/ada/thesis/./main.tex").as_deref(), Some("main.tex"));
        assert_eq!(map_input(unix, unix, "./chapters/intro.tex").as_deref(), Some("chapters/intro.tex"));
        assert_eq!(map_input(unix, unix, "chapters/../appendix.tex").as_deref(), Some("appendix.tex"));
        assert_eq!(map_input(unix, unix, "/usr/share/texlive/texmf-dist/tex/latex/base/article.cls"), None);
        assert_eq!(map_input(unix, unix, "../secrets.tex"), None);
        assert_eq!(map_input(unix, unix, "./../thesis-old/main.tex"), None);
        assert_eq!(map_input(unix, unix, "/home/ada/thesis-old/main.tex"), None);
        assert_eq!(map_input(unix, unix, ""), None);

        let win = Path::new(r"C:\Users\Ada\Thesis");
        assert_eq!(map_input(win, win, r"C:\Users\Ada\Thesis\main.tex").as_deref(), Some("main.tex"));
        assert_eq!(map_input(win, win, r"c:/users/ada/thesis/chapters/intro.tex").as_deref(), Some("chapters/intro.tex"));
        assert_eq!(map_input(win, win, r"C:\Users\Ada\Thesis\chapters/mit space.tex").as_deref(), Some("chapters/mit space.tex"));
        let verbatim = Path::new(r"\\?\C:\Users\Ada\Thesis");
        assert_eq!(map_input(verbatim, verbatim, r"C:\Users\Ada\Thesis\main.tex").as_deref(), Some("main.tex"));
        assert_eq!(map_input(win, win, r"C:\Users\Ada\Thesis"), None);
        assert_eq!(map_input(win, win, r"D:\Users\Ada\Thesis\main.tex"), None);
    }

    #[test]
    fn parses_columns_negative_values_and_units() {
        let text = "SyncTeX Version:1\nInput:1:./a.tex\nOutput:pdf\nMagnification:2000\nUnit:1\nX Offset:0\nY Offset:0\nContent:\n\
                    !100\n{1\n[1,3:0,0:100,100,0\n(1,4,7:65782,131564:657818,65782,0\nk1,4:-65782,131564:-65782\ng1,5:131564,131564\n)\n]\n}1\nPostamble:\n";
        let s = SyncTex::parse(text, Path::new("/p"));
        let n = &s.pages[0].nodes;
        assert_eq!(n.len(), 4);
        // Magnification 2000 doubles every length.
        assert!((n[1].x - 2.0).abs() < 1e-3 && (n[1].width - 20.0).abs() < 1e-3, "{:?}", n[1]);
        assert_eq!(n[1].line, 4);
        assert!(n[2].width < 0.0);
        assert_eq!(n[3].parent, Some(1));
        let spot = s.forward("a.tex", 5).unwrap();
        assert_eq!(spot.boxes.len(), 1);
        assert!((spot.boxes[0].width - 20.0).abs() < 1e-3);
    }

    #[test]
    fn nearest_prefers_the_line_below_on_ties() {
        let lines: BTreeSet<u32> = [3, 7].into();
        assert_eq!(nearest(&lines, 5), Some(7));
        assert_eq!(nearest(&lines, 4), Some(3));
        assert_eq!(nearest(&lines, 1), Some(3));
        assert_eq!(nearest(&lines, 9), Some(7));
        assert_eq!(nearest(&BTreeSet::new(), 1), None);
    }
}
