//! Jumping between the PDF and the source for Typst documents, the Typst
//! counterpart of `synctex.rs`.
//!
//! Typst needs no position file: every glyph in the laid-out document carries
//! the span of the syntax node it came from. After a build, `typst_engine`
//! keeps the document and the `World` it was compiled with (whose sources are
//! exactly the texts the spans point into) in a [`Snapshot`], so lookups don't
//! recompile.
//!
//! * forward  — the glyphs whose spans lie on the requested source line,
//!   merged into text-line boxes;
//! * backward — `typst_ide::jump_from_click`, which also handles shapes,
//!   images and transformed or clipped groups; a click beside the text falls
//!   back to the nearest glyph.
//!
//! Positions are PDF big points from the top-left corner of the page, as in
//! `synctex.rs` (Typst's `pt` is the big point).

use super::error::Result;
use super::synctex::{self, PdfRect, PdfSpot, SourceSpot};
use super::typst_engine::{project_file, KernWorld};
use std::collections::{BTreeSet, HashMap};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use typst::introspection::PagedPosition;
use typst::layout::{Abs, Frame, FrameItem, Point, Transform};
use typst::syntax::{FileId, LinkedNode, Source, Span, VirtualRoot};
use typst::{World, WorldExt};
use typst_ide::{IdeWorld, Jump};
use typst_layout::{Page, PagedDocument};

/// The result of the last successful Typst build of a project.
pub(super) struct Snapshot {
    pub main: String,
    pub world: KernWorld,
    pub doc: PagedDocument,
}

impl IdeWorld for KernWorld {
    fn upcast(&self) -> &dyn World {
        self
    }
}

/// Snapshots by project root. KernTeX has one project open at a time, but the
/// map keeps concurrent builds of different projects (tests) apart.
fn snapshots() -> MutexGuard<'static, HashMap<PathBuf, Arc<Snapshot>>> {
    static SNAPSHOTS: OnceLock<Mutex<HashMap<PathBuf, Arc<Snapshot>>>> = OnceLock::new();
    SNAPSHOTS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes the project's snapshot out (a build is starting).
pub(super) fn take(root: &Path) -> Option<Arc<Snapshot>> {
    snapshots().remove(root)
}

pub(super) fn put(root: &Path, snapshot: Arc<Snapshot>) {
    snapshots().insert(root.to_path_buf(), snapshot);
}

/// Drops the kept documents of every project except `keep` (all with `None`),
/// e.g. when a project is closed.
pub fn release(keep: Option<&Path>) {
    snapshots().retain(|root, _| Some(root.as_path()) == keep);
}

fn get(root: &Path, main_file: &str) -> Result<Arc<Snapshot>> {
    snapshots().get(root).filter(|s| synctex::same_path(&s.main, main_file)).cloned().ok_or_else(synctex::missing)
}

/// Where `line` (1-based) of `file` was typeset. Lines that produced no output
/// snap to the nearest line that did, preferring the one below.
pub fn forward(root: &Path, main_file: &str, file: &str, line: u32) -> Result<Option<PdfSpot>> {
    let snap = get(root, main_file)?;
    Ok(project_file(file).ok().and_then(|id| forward_in(&snap, id, line)))
}

/// The source line behind the point (x, y) on `page` (1-based).
pub fn backward(root: &Path, main_file: &str, page: u32, x: f64, y: f64) -> Result<Option<SourceSpot>> {
    let snap = get(root, main_file)?;
    Ok(backward_in(&snap, page, x, y))
}

fn forward_in(snap: &Snapshot, id: FileId, line: u32) -> Option<PdfSpot> {
    // Only the text the document was compiled from matches its spans. A file
    // the document doesn't use is read here for the first time and has no
    // glyphs, which gives `None`.
    let source = snap.world.source(id).ok()?;
    let mut line_of = HashMap::new();
    map_lines(&source, &LinkedNode::new(source.root()), &mut line_of);

    // (line, page index, glyph box)
    let mut hits: Vec<(u32, usize, PdfRect)> = Vec::new();
    for (i, page) in snap.doc.pages().iter().enumerate() {
        glyphs(page, &mut |span, rect| {
            if let Some(&l) = line_of.get(&span) {
                hits.push((l, i, rect));
            }
        });
    }
    let lines: BTreeSet<u32> = hits.iter().map(|h| h.0).collect();
    let found = synctex::nearest(&lines, line)?;

    // A line split over a page break: the page with most of it.
    let mut per_page: HashMap<usize, usize> = HashMap::new();
    for (_, p, _) in hits.iter().filter(|h| h.0 == found) {
        *per_page.entry(*p).or_default() += 1;
    }
    let page = per_page.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))?.0;
    let rects: Vec<PdfRect> = hits.into_iter().filter(|h| h.0 == found && h.1 == page).map(|h| h.2).collect();
    Some(PdfSpot { page: page as u32 + 1, boxes: line_boxes(rects), line: found })
}

/// Maps the spans of all syntax nodes that sit on a single line to that line
/// (1-based). Nodes spanning several lines (paragraphs, blocks) are left out:
/// their glyphs belong to the lines of their children.
fn map_lines(source: &Source, node: &LinkedNode, out: &mut HashMap<Span, u32>) {
    let range = node.range();
    let lines = source.lines();
    if !node.span().is_detached() {
        let first = lines.byte_to_line(range.start);
        let last = lines.byte_to_line(range.end.saturating_sub(1).max(range.start));
        if let (Some(a), Some(b)) = (first, last) {
            if a == b {
                out.insert(node.span(), a as u32 + 1);
            }
        }
    }
    for child in node.children() {
        map_lines(source, &child, out);
    }
}

/// Unites the glyph boxes of each text line (boxes that overlap vertically).
fn line_boxes(mut rects: Vec<PdfRect>) -> Vec<PdfRect> {
    rects.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let mut out: Vec<PdfRect> = Vec::new();
    for r in rects {
        let mid = r.y + r.height / 2.0;
        match out.iter_mut().find(|b| mid >= b.y && mid <= b.y + b.height) {
            Some(b) => *b = union(b, &r),
            None => out.push(r),
        }
    }
    out.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    out
}

fn union(a: &PdfRect, b: &PdfRect) -> PdfRect {
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = ((a.x + a.width).max(b.x + b.width), (a.y + a.height).max(b.y + b.height));
    PdfRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
}

fn backward_in(snap: &Snapshot, page: u32, x: f64, y: f64) -> Option<SourceSpot> {
    let n = NonZeroUsize::new(page as usize)?;
    let p = snap.doc.pages().get(n.get() - 1)?;
    // The PDF page includes the bleed; the frame doesn't.
    let point = Point::new(Abs::pt(x) - p.bleed.left, Abs::pt(y) - p.bleed.top);
    if let Some(Jump::File(id, offset)) = typst_ide::jump_from_click(&snap.world, &snap.doc, &PagedPosition { page: n, point }) {
        if let Some(spot) = source_spot(&snap.world, id, offset) {
            return Some(spot);
        }
    }

    // Beside the text, on a link or on text from a package: the nearest
    // glyph from the project, where a line beside the pointer beats one above
    // or below it (as in `synctex.rs`).
    let mut best: Option<(f64, Span)> = None;
    glyphs(p, &mut |span, r| {
        if !span.id().is_some_and(|id| matches!(id.root(), VirtualRoot::Project)) {
            return;
        }
        let dx = (r.x - x).max(0.0).max(x - (r.x + r.width));
        let dy = (r.y - y).max(0.0).max(y - (r.y + r.height));
        let d = dy + dx * 0.1;
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, span));
        }
    });
    let span = best?.1;
    source_spot(&snap.world, span.id()?, snap.world.range(span)?.start)
}

/// A byte offset in a project file as file and 1-based line. Files from
/// packages give `None`.
fn source_spot(world: &KernWorld, id: FileId, offset: usize) -> Option<SourceSpot> {
    if !matches!(id.root(), VirtualRoot::Project) {
        return None;
    }
    let source = world.source(id).ok()?;
    let line = source.lines().byte_to_line(offset.min(source.text().len()))?;
    Some(SourceSpot { file: id.vpath().get_with_slash().trim_start_matches('/').to_string(), line: line as u32 + 1 })
}

/// Calls `f` with the span and the box (in PDF coordinates) of every glyph on
/// the page that came from a source file.
fn glyphs(page: &Page, f: &mut impl FnMut(Span, PdfRect)) {
    let origin = Transform::translate(page.bleed.left, page.bleed.top);
    walk(&page.frame, origin, f);
}

fn walk(frame: &Frame, ts: Transform, f: &mut impl FnMut(Span, PdfRect)) {
    for (pos, item) in frame.items() {
        match item {
            FrameItem::Group(group) => {
                walk(&group.frame, ts.pre_concat(Transform::translate(pos.x, pos.y)).pre_concat(group.transform), f);
            }
            FrameItem::Text(text) => {
                let metrics = text.font.metrics();
                let top = pos.y - metrics.ascender.at(text.size);
                let bottom = pos.y - metrics.descender.at(text.size);
                let mut x = pos.x;
                for glyph in &text.glyphs {
                    let width = glyph.x_advance.at(text.size);
                    let span = glyph.span.0;
                    if !span.is_detached() {
                        f(span, bounds(ts, Point::new(x, top), Point::new(x + width, bottom)));
                    }
                    x += width;
                }
            }
            _ => {}
        }
    }
}

/// The axis-aligned box around the rectangle `a`–`b` after `ts`.
fn bounds(ts: Transform, a: Point, b: Point) -> PdfRect {
    let corners = [a, Point::new(b.x, a.y), Point::new(a.x, b.y), b].map(|p| p.transform(ts));
    let xs = corners.map(|p| p.x.to_pt());
    let ys = corners.map(|p| p.y.to_pt());
    let x0 = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let x1 = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let y0 = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let y1 = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    PdfRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::compile::CancelHandle;
    use crate::core::project;
    use crate::core::typst_engine::compile;
    use std::fs;

    const MAIN: &str = "#set page(width: 300pt, height: 200pt, margin: 20pt)\n\
                        = Heading\n\
                        First paragraph text.\n\
                        \n\
                        Second paragraph here.\n\
                        #include \"chapters/a.typ\"\n";
    const CHAPTER: &str = "#pagebreak()\nChapter text on page two.\n";

    fn build(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kerntex-typst-sync-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        project::write_text(&root, "main.typ", MAIN).unwrap();
        project::write_text(&root, "chapters/a.typ", CHAPTER).unwrap();
        let res = compile(&root, "main.typ", &CancelHandle::default(), |_| {}).unwrap();
        assert!(res.ok, "{:?}", res.diagnostics);
        root
    }

    fn center(r: &PdfRect) -> (f64, f64) {
        (r.x + r.width / 2.0, r.y + r.height / 2.0)
    }

    #[test]
    fn forward_finds_lines_in_main_and_included_files() {
        let root = build("forward");
        let heading = forward(&root, "main.typ", "main.typ", 2).unwrap().expect("heading");
        let first = forward(&root, "main.typ", "main.typ", 3).unwrap().expect("first paragraph");
        assert_eq!((first.page, first.line), (1, 3));
        assert_eq!(first.boxes.len(), 1, "{first:?}");
        let b = first.boxes[0];
        // Inside the page margins, below the heading, one text line high.
        assert!(b.x >= 19.0 && b.x + b.width <= 281.0 && b.width > 50.0, "{b:?}");
        assert!(b.height > 5.0 && b.height < 20.0, "{b:?}");
        assert!(b.y > heading.boxes[0].y + heading.boxes[0].height - 1.0, "{heading:?} {first:?}");

        // A blank line snaps to the next line with output.
        let blank = forward(&root, "main.typ", "main.typ", 4).unwrap().unwrap();
        assert_eq!(blank.line, 5);
        assert!(blank.boxes[0].y > b.y);

        let chapter = forward(&root, "main.typ", "chapters/a.typ", 2).unwrap().expect("chapter");
        assert_eq!((chapter.page, chapter.line), (2, 2));
        assert_eq!(chapter.boxes.len(), 1);

        // A file the document doesn't use.
        project::write_text(&root, "unused.typ", "Not included\n").unwrap();
        assert_eq!(forward(&root, "main.typ", "unused.typ", 1).unwrap(), None);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn backward_finds_the_source_line() {
        let root = build("backward");
        for (file, line) in [("main.typ", 2), ("main.typ", 3), ("main.typ", 5), ("chapters/a.typ", 2)] {
            let spot = forward(&root, "main.typ", file, line).unwrap().unwrap();
            let (x, y) = center(&spot.boxes[0]);
            let back = backward(&root, "main.typ", spot.page, x, y).unwrap();
            assert_eq!(back, Some(SourceSpot { file: file.into(), line }), "{file}:{line} at ({x}, {y})");
        }
        // In the left margin, beside the second paragraph.
        let second = forward(&root, "main.typ", "main.typ", 5).unwrap().unwrap();
        let (_, y) = center(&second.boxes[0]);
        assert_eq!(backward(&root, "main.typ", 1, 5.0, y).unwrap(), Some(SourceSpot { file: "main.typ".into(), line: 5 }));
        assert_eq!(backward(&root, "main.typ", 9, 50.0, 50.0).unwrap(), None);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_failed_build_keeps_the_last_document() {
        let root = build("failed");
        project::write_text(&root, "main.typ", "#unknownfunc(1)\n").unwrap();
        let res = compile(&root, "main.typ", &CancelHandle::default(), |_| {}).unwrap();
        assert!(!res.ok);
        // The old PDF is still shown, and jumps still match it.
        assert_eq!(forward(&root, "main.typ", "main.typ", 3).unwrap().unwrap().line, 3);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn without_a_build_there_is_no_position_data() {
        let root = std::env::temp_dir().join(format!("kerntex-typst-sync-none-{}", std::process::id()));
        let err = forward(&root, "main.typ", "main.typ", 1).unwrap_err();
        assert_eq!(err.code, Some("synctexMissing"));
        assert!(backward(&root, "main.typ", 1, 0.0, 0.0).is_err());
    }
}
