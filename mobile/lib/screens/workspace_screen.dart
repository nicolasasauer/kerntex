import 'package:flutter/material.dart';
import 'package:share_plus/share_plus.dart';

import '../app.dart';
import '../backend/models.dart';
import '../state/workspace.dart';
import '../theme.dart';
import '../widgets/common.dart';
import 'panels/files_panel.dart';
import 'panels/git_panel.dart';
import 'panels/problems_panel.dart';
import 'settings_screen.dart';

/// Wider than this, the panels sit side by side (tablets, landscape).
const wideLayout = 840.0;

/// One open project. Phone: one panel at a time with a tab bar. Tablet:
/// files, problems and Git in a side panel next to the editor and the PDF.
class WorkspaceScreen extends StatefulWidget {
  const WorkspaceScreen({super.key, required this.info});

  final ProjectInfo info;

  @override
  State<WorkspaceScreen> createState() => _WorkspaceScreenState();
}

class _WorkspaceScreenState extends State<WorkspaceScreen> with WidgetsBindingObserver {
  Workspace? _workspace;
  bool _conflictShown = false;
  bool _closing = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_workspace != null) return;
    final scope = AppScope.of(context);
    _workspace = Workspace(api: scope.api, settings: scope.settings, info: widget.info)
      ..addListener(_onChange)
      ..start();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _workspace
      ?..removeListener(_onChange)
      ..dispose();
    super.dispose();
  }

  /// Nothing is lost when the app leaves the screen.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.paused || state == AppLifecycleState.inactive) _workspace?.saveAll(quiet: true);
  }

  void _onChange() {
    final conflict = _workspace?.conflict;
    if (conflict != null && !_conflictShown) _askConflict(conflict);
  }

  Future<void> _askConflict(DiskConflict conflict) async {
    _conflictShown = true;
    final keepMine = await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (context) => AlertDialog(
        title: Text(conflict.deleted ? '“${conflict.path}” was deleted' : '“${conflict.path}” changed on disk'),
        content: Text(
          conflict.deleted ? 'The file was deleted outside KernTeX (for example by a Git pull) while you were editing it.' : 'The file was changed outside KernTeX (for example by a Git pull) while you were editing it. Which version do you want to keep?',
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: Text(conflict.deleted ? 'Close the file' : 'Load from disk')),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: Text(conflict.deleted ? 'Save it again' : 'Keep mine')),
        ],
      ),
    );
    _conflictShown = false;
    await _workspace?.resolveConflict(keepMine: keepMine ?? false);
  }

  Future<void> _close() async {
    if (_closing) return;
    _closing = true;
    await _workspace?.close();
    if (mounted) Navigator.pop(context);
  }

  /// kind: "pdf", "zip" or "clean-zip".
  Future<void> _share(String kind) async {
    final ws = _workspace!;
    if (!await ws.saveAll()) return;
    await ws.guard(() async {
      final path = await ws.api.exportForShare(ws.root, ws.mainFile, kind);
      await SharePlus.instance.share(ShareParams(files: [XFile(path)]));
    });
  }

  @override
  Widget build(BuildContext context) {
    final ws = _workspace!;
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _close();
      },
      child: NoticeListener(
        notices: ws.notices,
        child: ListenableBuilder(
          listenable: ws,
          builder: (context, _) {
            final wide = MediaQuery.sizeOf(context).width >= wideLayout;
            return Scaffold(
              appBar: _appBar(context, ws),
              body: wide ? _WideBody(ws) : _PhoneBody(ws),
              bottomNavigationBar: wide ? null : _tabBar(context, ws),
            );
          },
        ),
      ),
    );
  }

  PreferredSizeWidget _appBar(BuildContext context, Workspace ws) {
    final c = context.kern;
    final file = ws.activeFile;
    return AppBar(
      leading: IconButton(tooltip: 'Close project', icon: const Icon(Icons.arrow_back), onPressed: _close),
      titleSpacing: 0,
      title: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(ws.info.name, maxLines: 1, overflow: TextOverflow.ellipsis),
          if (file != null)
            Text(
              '${file.path}${file.dirty ? ' •' : ''}',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: 12, fontWeight: FontWeight.normal, color: c.textMuted),
            ),
        ],
      ),
      actions: [
        if (ws.compiling)
          IconButton(tooltip: 'Stop compiling', icon: const Icon(Icons.stop_circle_outlined), onPressed: ws.cancelCompile)
        else
          IconButton(
            tooltip: 'Save and compile',
            icon: Icon(Icons.play_arrow, color: c.accent),
            onPressed: ws.compile,
          ),
        PopupMenuButton<void>(
          tooltip: 'More',
          itemBuilder: (_) => [
            PopupMenuItem(enabled: ws.pdfPath != null, onTap: () => _share('pdf'), child: const Text('Share PDF')),
            PopupMenuItem(onTap: () => _share('zip'), child: const Text('Share project (ZIP)')),
            PopupMenuItem(onTap: () => _share('clean-zip'), child: const Text('Share sources only (ZIP)')),
            const PopupMenuDivider(),
            PopupMenuItem(
              onTap: () => Navigator.push(context, MaterialPageRoute<void>(builder: (_) => const SettingsScreen())),
              child: const Text('Settings'),
            ),
          ],
        ),
      ],
      // DESIGN.md, rule 2: a long operation says where it is.
      bottom: ws.compiling
          ? PreferredSize(
              preferredSize: const Size.fromHeight(26),
              child: Column(
                children: [
                  const LinearProgressIndicator(minHeight: 2),
                  Container(
                    height: 24,
                    alignment: Alignment.centerLeft,
                    padding: const EdgeInsets.symmetric(horizontal: 16),
                    child: Text(
                      [
                        ws.progress?.stage ?? 'Starting',
                        if (ws.progress?.detail != null) ws.progress!.detail!,
                        if (ws.progress != null) '${(ws.progress!.elapsedMs / 1000).toStringAsFixed(1)} s',
                      ].join(' – '),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(fontSize: 12, color: c.textMuted),
                    ),
                  ),
                ],
              ),
            )
          : null,
    );
  }

  Widget _tabBar(BuildContext context, Workspace ws) {
    final c = context.kern;
    final changes = ws.git?.changes.length ?? 0;
    Widget badge(int count, Color color, Widget icon) =>
        count == 0 ? icon : Badge(label: Text('$count'), backgroundColor: color, textColor: c.onAccent, child: icon);
    return NavigationBar(
      selectedIndex: ws.panel.index,
      onDestinationSelected: (i) => ws.show(Panel.values[i]),
      destinations: [
        const NavigationDestination(icon: Icon(Icons.folder_outlined), label: 'Files'),
        const NavigationDestination(icon: Icon(Icons.edit_outlined), label: 'Edit'),
        const NavigationDestination(icon: Icon(Icons.picture_as_pdf_outlined), label: 'PDF'),
        NavigationDestination(
          icon: badge(
            ws.errorCount > 0 ? ws.errorCount : ws.warningCount,
            ws.errorCount > 0 ? c.danger : c.warning,
            const Icon(Icons.report_problem_outlined),
          ),
          label: 'Problems',
        ),
        NavigationDestination(icon: badge(changes, c.accent, const Icon(Icons.commit)), label: 'Git'),
      ],
    );
  }
}

Widget _editor(BuildContext context, Workspace ws) => ws.activeFile == null
    ? EmptyState(
        icon: Icons.edit_note,
        title: 'No file open',
        body: 'Choose a file to edit it.',
        action: OutlinedButton(onPressed: () => ws.show(Panel.files), child: const Text('Show files')),
      )
    : AppScope.of(context).editorBuilder(ws);

Widget _pdf(BuildContext context, Workspace ws) => ws.pdfPath == null
    ? EmptyState(
        icon: Icons.picture_as_pdf_outlined,
        title: 'No PDF yet',
        body: 'Compile the document to see it here.',
        action: FilledButton.icon(
          onPressed: ws.compiling ? null : ws.compile,
          icon: const Icon(Icons.play_arrow),
          label: const Text('Compile'),
        ),
      )
    : AppScope.of(context).pdfBuilder(ws, ws.pdfPath!);

class _PhoneBody extends StatelessWidget {
  const _PhoneBody(this.ws);
  final Workspace ws;

  @override
  Widget build(BuildContext context) =>
      // All panels stay alive: the editor keeps its undo history and the PDF its place.
      IndexedStack(
        index: ws.panel.index,
        children: [FilesPanel(ws), _editor(context, ws), _pdf(context, ws), ProblemsPanel(ws), GitPanel(ws)],
      );
}

class _WideBody extends StatelessWidget {
  const _WideBody(this.ws);
  final Workspace ws;

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    // Editor and PDF are always there; the tab chooses the side panel.
    final side = switch (ws.panel) {
      Panel.problems => Panel.problems,
      Panel.git => Panel.git,
      _ => Panel.files,
    };
    return Row(
      children: [
        SizedBox(
          width: 320,
          child: Column(
            children: [
              Padding(
                padding: const EdgeInsets.all(8),
                child: SegmentedButton<Panel>(
                  showSelectedIcon: false,
                  segments: [
                    const ButtonSegment(value: Panel.files, label: Text('Files')),
                    ButtonSegment(
                      value: Panel.problems,
                      label: Text(ws.diagnostics.isEmpty ? 'Problems' : 'Problems (${ws.diagnostics.length})'),
                    ),
                    const ButtonSegment(value: Panel.git, label: Text('Git')),
                  ],
                  selected: {side},
                  onSelectionChanged: (s) => ws.show(s.first),
                ),
              ),
              Expanded(
                child: IndexedStack(
                  index: [Panel.files, Panel.problems, Panel.git].indexOf(side),
                  children: [FilesPanel(ws), ProblemsPanel(ws), GitPanel(ws)],
                ),
              ),
            ],
          ),
        ),
        VerticalDivider(width: 1, color: c.border),
        Expanded(child: _editor(context, ws)),
        VerticalDivider(width: 1, color: c.border),
        Expanded(child: _pdf(context, ws)),
      ],
    );
  }
}
