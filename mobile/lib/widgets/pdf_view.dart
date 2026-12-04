import 'package:flutter/material.dart';
import 'package:pdfrx/pdfrx.dart';

import '../state/workspace.dart';
import '../theme.dart';
import 'common.dart';

/// A PDF, rendered natively (PDFium). With a [workspace] it is the compiled
/// document: it reloads after every build at the same place, highlights the
/// spot of "Show in PDF", and a long press opens the source line behind it.
class PdfPane extends StatefulWidget {
  const PdfPane({super.key, this.workspace, required this.path});

  final Workspace? workspace;
  final String path;

  @override
  State<PdfPane> createState() => _PdfPaneState();
}

class _PdfPaneState extends State<PdfPane> {
  final _controller = PdfViewerController();
  PdfDocument? _document;
  int _revision = 0;

  /// Where the view was before a reload, to return there.
  Matrix4? _restore;
  Object? _shownSpot;

  Workspace? get _ws => widget.workspace;

  @override
  void initState() {
    super.initState();
    _revision = _ws?.pdfRevision ?? 0;
    _ws?.addListener(_onWorkspace);
  }

  @override
  void dispose() {
    _ws?.removeListener(_onWorkspace);
    super.dispose();
  }

  void _onWorkspace() {
    final ws = _ws!;
    if (ws.pdfRevision != _revision) {
      _restore = _controller.isReady ? _controller.value.clone() : null;
      _document = null;
      setState(() => _revision = ws.pdfRevision);
    } else if (!identical(ws.pdfSpot, _shownSpot)) {
      _goToSpot();
    }
  }

  /// Scrolls to the spot of "Show in PDF" and repaints its highlight.
  void _goToSpot() {
    final spot = _ws?.pdfSpot;
    final doc = _document;
    _shownSpot = spot;
    if (!_controller.isReady || doc == null) return;
    _controller.invalidate();
    if (spot == null || spot.boxes.isEmpty || spot.page < 1 || spot.page > doc.pages.length) return;
    final pageRect = _controller.layout.pageLayouts[spot.page - 1];
    final scale = pageRect.width / doc.pages[spot.page - 1].width;
    Rect? area;
    for (final b in spot.boxes) {
      final r = Rect.fromLTWH(pageRect.left + b.x * scale, pageRect.top + b.y * scale, b.width * scale, b.height * scale);
      area = area?.expandToInclude(r) ?? r;
    }
    _controller.ensureVisible(area!, margin: 80);
  }

  void _paintSpot(Canvas canvas, Rect pageRect, PdfPage page) {
    final spot = _ws?.pdfSpot;
    if (spot == null || spot.page != page.pageNumber) return;
    final scale = pageRect.width / page.width;
    final paint = Paint()..color = context.kern.accent.withValues(alpha: 0.25);
    for (final b in spot.boxes) {
      final r = Rect.fromLTWH(pageRect.left + b.x * scale, pageRect.top + b.y * scale, b.width * scale, b.height * scale).inflate(2);
      canvas.drawRRect(RRect.fromRectAndRadius(r, const Radius.circular(3)), paint);
    }
  }

  /// A long press on the page: PDF → source.
  bool _onTap(BuildContext context, PdfViewerController controller, PdfViewerGeneralTapHandlerDetails details) {
    final ws = _ws;
    if (ws == null || details.type != PdfViewerGeneralTapType.longPress) return false;
    final hit = controller.getPdfPageHitTestResult(details.documentPosition, useDocumentLayoutCoordinates: true);
    if (hit == null) return false;
    // PDF coordinates start at the bottom-left; the core wants top-left.
    ws.showInSource(hit.page.pageNumber, hit.offset.x, hit.page.height - hit.offset.y);
    return true;
  }

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    return ColoredBox(
      color: c.pdfBg,
      child: PdfViewer.file(
        widget.path,
        // A new build is a new file content: load it again.
        key: ValueKey('${widget.path}#$_revision'),
        controller: _controller,
        params: PdfViewerParams(
          backgroundColor: c.pdfBg,
          pagePaintCallbacks: [_paintSpot],
          onGeneralTap: _onTap,
          onViewerReady: (document, controller) {
            _document = document;
            final restore = _restore;
            _restore = null;
            if (restore != null) controller.value = restore;
            if (_ws?.pdfSpot != null) _goToSpot();
          },
          errorBannerBuilder: (context, error, stackTrace, documentRef) => EmptyState(
            icon: Icons.broken_image_outlined,
            title: 'The PDF couldn’t be shown',
            body: '$error\n\nCompile again; if it stays like this, the PDF is damaged.',
          ),
        ),
      ),
    );
  }
}
