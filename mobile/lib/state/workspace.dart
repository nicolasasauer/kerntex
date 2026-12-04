import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../backend/api.dart';
import '../backend/backend.dart';
import '../backend/models.dart';
import 'settings.dart';

/// What the workspace needs from the editor (a WebView with CodeMirror, see
/// `widgets/editor_view.dart`; a plain text field in tests).
abstract class EditorBridge {
  /// Shows [path]; [text] is used the first time (later the kept state).
  void open(String path, String text);
  void close(String path);
  void rename(String from, String to);

  /// The current text of an open file; null if the editor doesn't have it.
  Future<String?> text(String path);

  /// A new version from disk.
  void reload(String path, String text);
  void gotoLine(int line, [int? column, int? endColumn]);
  void setDiagnostics(List<Diagnostic> diagnostics);
  void setRefs(Object? refs);

  /// The main file's text while another file is open, else null.
  void setPreamble(String? text);
  void addPackage(String pkg);
}

/// A text file that is open in the editor.
class OpenFile {
  OpenFile(this.path, String raw) : saved = toEditorText(raw), eol = raw.contains('\r\n') ? '\r\n' : '\n', diskTag = contentTag(raw);

  String path;

  /// The text as last loaded or saved, with `\n` line endings.
  String saved;

  /// The file's own line ending, kept when saving.
  final String eol;

  /// [contentTag] of the bytes on disk as last loaded or saved.
  String diskTag;
  bool dirty = false;

  String toDisk(String text) => eol == '\n' ? text : text.replaceAll('\n', eol);
}

String toEditorText(String raw) => raw.replaceAll('\r\n', '\n');

/// Same fingerprint as `project::content_tag` in Rust: UTF-8 byte length plus
/// FNV-1a (32 bit). A save sends it so the core can refuse to overwrite a
/// file that changed on disk in the meantime.
String contentTag(String text) {
  final bytes = utf8.encode(text);
  var h = 0x811c9dc5;
  for (final b in bytes) {
    h = ((h ^ b) * 0x01000193) & 0xFFFFFFFF;
  }
  return '${bytes.length}-${h.toRadixString(16).padLeft(8, '0')}';
}

final _imageExt = RegExp(r'\.(png|jpe?g|gif|webp|bmp)$', caseSensitive: false);
bool isImage(String path) => _imageExt.hasMatch(path);
bool isPdf(String path) => path.toLowerCase().endsWith('.pdf');
bool isTypst(String path) => path.toLowerCase().endsWith('.typ');

enum NoticeKind { info, success, error }

/// A short message for the user; the screen shows it as a snack bar.
class Notice {
  const Notice(this.kind, this.title, {this.body, this.actionLabel, this.action});

  factory Notice.error(Object error) {
    final e = error is AppError ? error : AppError.internal(error);
    final rest = [e.detail, e.hint].whereType<String>().join('\n\n');
    return Notice(NoticeKind.error, '${e.sourceLabel}: ${e.title}', body: rest.isEmpty ? null : rest);
  }

  final NoticeKind kind;
  final String title;
  final String? body;
  final String? actionLabel;
  final VoidCallback? action;
}

/// A save that the core refused because the file changed outside KernTeX.
class DiskConflict {
  const DiskConflict(this.path, {required this.deleted});
  final String path;
  final bool deleted;
}

/// The panels of the workspace, in the order of the tab bar.
enum Panel { files, edit, pdf, problems, git }

/// Builds faster than this keep compiling on every autosave.
const fastBuild = Duration(seconds: 5);
const autosaveDelay = Duration(milliseconds: 1500);

/// One open project: its files, the editor's content, the last build, Git.
class Workspace extends ChangeNotifier {
  Workspace({required this.api, required this.settings, required this.info}) : tree = info.tree, mainFile = info.mainFile;

  final Api api;
  final Settings settings;
  final ProjectInfo info;

  List<FileNode> tree;
  String? mainFile;
  Panel panel = Panel.edit;

  final files = <String, OpenFile>{};
  String? active;
  EditorBridge? _editor;

  bool compiling = false;
  Progress? progress;
  CompileResult? result;
  List<Diagnostic> diagnostics = const [];

  /// The compiled PDF; [pdfRevision] changes whenever the file was rewritten.
  String? pdfPath;
  int pdfRevision = 0;

  /// Where the editor's line is in the PDF, after "Show in PDF".
  PdfSpot? pdfSpot;

  GitStatus? git;

  /// Set while a save waits for the user's decision.
  DiskConflict? conflict;

  final _notices = StreamController<Notice>.broadcast();
  Stream<Notice> get notices => _notices.stream;

  StreamSubscription<BackendEvent>? _events;
  Timer? _autosave;
  Object? _refs;
  bool _disposed = false;

  String get root => info.root;
  OpenFile? get activeFile => files[active];
  int get errorCount => diagnostics.where((d) => d.severity == 'error').length;
  int get warningCount => diagnostics.where((d) => d.severity == 'warning').length;
  String get flavor => info.settings['flavor'] as String? ?? info.hintFlavor ?? 'xelatex';

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  void notify(Notice notice) {
    if (!_disposed) _notices.add(notice);
  }

  /// Runs [action]; an error becomes a notice. Returns false if it failed.
  Future<bool> guard(Future<void> Function() action) async {
    try {
      await action();
      return true;
    } catch (e) {
      notify(Notice.error(e));
      return false;
    }
  }

  void show(Panel p) {
    panel = p;
    _changed();
  }

  // ---------- Lifecycle ----------

  Future<void> start() async {
    _events = api.events.listen(_onEvent);
    await guard(() => api.watchProject(root));
    final main = mainFile;
    if (main != null) {
      await guard(() async => pdfPath = await api.pdfPath(root, main));
      await openFile(main);
    } else {
      panel = Panel.files;
    }
    _changed();
    unawaited(refreshGit());
    unawaited(_scanRefs());
  }

  /// Saves what is open and lets go of the project.
  Future<void> close() async {
    _autosave?.cancel();
    await saveAll(quiet: true);
    _disposed = true;
    unawaited(_events?.cancel());
    try {
      await api.unwatchProject();
    } catch (_) {
      // The project is closing anyway.
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _autosave?.cancel();
    _events?.cancel();
    _notices.close();
    super.dispose();
  }

  void _onEvent(BackendEvent event) {
    switch (event.name) {
      case 'compile://progress':
        progress = Progress.fromJson(asMap(event.payload));
        _changed();
      case 'fs://changed':
        final payload = asMap(event.payload);
        if (payload['root'] == root) unawaited(_onDiskChange([for (final c in payload['changes'] as List) asMap(c)]));
    }
  }

  Future<void> _onDiskChange(List<Map<String, Object?>> changes) async {
    await refreshTree();
    for (final change in changes) {
      final file = files[change['path']];
      // Unsaved edits win here; the next save asks which version to keep.
      if (file == null || file.dirty || change['exists'] != true) continue;
      await guard(() async {
        final raw = await api.readFile(root, file.path);
        if (contentTag(raw) == file.diskTag) return;
        file
          ..saved = toEditorText(raw)
          ..diskTag = contentTag(raw);
        _editor?.reload(file.path, file.saved);
      });
    }
    unawaited(refreshGit());
  }

  // ---------- Editor ----------

  /// The editor is on screen (again): give it what is open.
  void attachEditor(EditorBridge editor) {
    _editor = editor;
    editor
      ..setRefs(_refs)
      ..setDiagnostics(diagnostics);
    final file = activeFile;
    if (file != null) {
      editor.open(file.path, file.saved);
      unawaited(_sendPreamble());
    }
  }

  void detachEditor(EditorBridge editor) {
    if (identical(_editor, editor)) _editor = null;
  }

  /// Opens a text file in the editor and, with [line], jumps there.
  Future<void> openFile(String path, {int? line, int? column, int? endColumn}) async {
    if (!files.containsKey(path)) {
      final ok = await guard(() async => files[path] = OpenFile(path, await api.readFile(root, path)));
      if (!ok) return;
    }
    if (active != path) {
      active = path;
      _editor?.open(path, files[path]!.saved);
      unawaited(_sendPreamble());
    }
    panel = Panel.edit;
    _changed();
    if (line != null) _editor?.gotoLine(line, column, endColumn);
  }

  Future<void> _sendPreamble() async {
    final main = mainFile;
    if (main == null || main == active) return _editor?.setPreamble(null);
    final open = files[main];
    String? text = open == null ? null : await _editor?.text(main) ?? open.saved;
    try {
      text ??= toEditorText(await api.readFile(root, main));
    } catch (_) {
      // No preamble: the editor just can't check packages.
    }
    _editor?.setPreamble(text);
  }

  void closeFile(String path) {
    files.remove(path);
    _editor?.close(path);
    if (active == path) {
      active = files.keys.lastOrNull;
      final next = activeFile;
      if (next != null) _editor?.open(next.path, next.saved);
    }
    _changed();
  }

  /// The editor reports that [path] was edited.
  void onEdited(String path) {
    final file = files[path];
    if (file == null) return;
    if (!file.dirty) {
      file.dirty = true;
      _changed();
    }
    _autosave?.cancel();
    _autosave = Timer(autosaveDelay, () async {
      if (await saveAll(quiet: true) && _autosaveShouldCompile()) unawaited(compile());
    });
  }

  /// Quick documents compile on every autosave (feels live); long builds
  /// only on the compile button, so the engine doesn't run all the time.
  bool _autosaveShouldCompile() =>
      settings.autoCompile && !compiling && mainFile != null && (result?.durationMs ?? 0) < fastBuild.inMilliseconds;

  /// The quick fix of a "missing package" problem: adds it to the main file.
  Future<void> addPackage(String pkg) async {
    final main = mainFile;
    if (main == null) return;
    await openFile(main);
    _editor?.addPackage(pkg);
    notify(Notice(NoticeKind.success, 'Added \\usepackage{$pkg} to $main'));
  }

  // ---------- Saving ----------

  /// Saves [path]. [force] overwrites whatever is on disk ("Keep mine").
  Future<bool> saveFile(String path, {bool force = false, bool quiet = false}) async {
    final file = files[path];
    if (file == null) return true;
    final text = await _editor?.text(path) ?? file.saved;
    if (!file.dirty && text == file.saved && !force) return true;
    final raw = file.toDisk(text);
    try {
      await api.writeFile(root, path, raw, force ? null : file.diskTag);
    } on AppError catch (e) {
      if (e.code == 'changedOnDisk' || e.code == 'deletedOnDisk') {
        conflict = DiskConflict(path, deleted: e.code == 'deletedOnDisk');
        _changed();
      } else if (!quiet || conflict == null) {
        notify(Notice.error(e));
      }
      return false;
    }
    file
      ..saved = text
      ..diskTag = contentTag(raw)
      ..dirty = false;
    _changed();
    return true;
  }

  Future<bool> saveAll({bool quiet = false}) async {
    _autosave?.cancel();
    var ok = true;
    for (final path in files.keys.toList()) {
      ok = await saveFile(path, quiet: quiet) && ok;
    }
    return ok;
  }

  /// The user's answer to a [DiskConflict].
  Future<void> resolveConflict({required bool keepMine}) async {
    final c = conflict;
    if (c == null) return;
    conflict = null;
    _changed();
    final file = files[c.path];
    if (file == null) return;
    if (keepMine) {
      await saveFile(c.path, force: true);
    } else if (c.deleted) {
      closeFile(c.path);
    } else {
      await guard(() async {
        final raw = await api.readFile(root, c.path);
        file
          ..saved = toEditorText(raw)
          ..diskTag = contentTag(raw)
          ..dirty = false;
        _editor?.reload(c.path, file.saved);
        _changed();
      });
    }
  }

  // ---------- Compiling ----------

  /// Saves everything and compiles the main file.
  Future<void> compile() async {
    final main = mainFile;
    if (main == null) {
      notify(const Notice(NoticeKind.info, 'No main file', body: 'Long-press a .tex or .typ file in Files and choose “Set as main file”.'));
      return;
    }
    if (compiling || !await saveAll()) return;
    compiling = true;
    progress = null;
    _changed();
    try {
      final r = await api.compile(root: root, mainFile: main, engine: 'tectonic', flavor: flavor);
      if (r.canceled) return;
      result = r;
      diagnostics = r.diagnostics;
      _editor?.setDiagnostics(diagnostics);
      if (r.pdfPath != null) {
        pdfPath = r.pdfPath;
        pdfRevision++;
        pdfSpot = null;
      }
      final seconds = (r.durationMs / 1000).toStringAsFixed(1);
      if (r.ok) {
        final warnings = r.warnings == 0 ? '' : ', ${r.warnings} warning${r.warnings == 1 ? '' : 's'}';
        if (panel != Panel.pdf) {
          notify(Notice(NoticeKind.success, 'Compiled in $seconds s$warnings', actionLabel: 'Show PDF', action: () => show(Panel.pdf)));
        }
      } else {
        notify(
          Notice(
            NoticeKind.error,
            '${r.engineLabel}: ${r.errors} error${r.errors == 1 ? '' : 's'}',
            body: r.diagnostics.where((d) => d.severity == 'error').firstOrNull?.message,
            actionLabel: 'Show problems',
            action: () => show(Panel.problems),
          ),
        );
      }
    } catch (e) {
      notify(Notice.error(e));
    } finally {
      compiling = false;
      progress = null;
      _changed();
      unawaited(_scanRefs());
    }
  }

  Future<void> cancelCompile() => guard(api.cancelCompile);

  /// Jumps to a problem's place in the source.
  Future<void> openDiagnostic(Diagnostic d) async {
    final file = d.file;
    if (file != null) await openFile(file, line: d.line, column: d.column, endColumn: d.endColumn);
  }

  /// Source → PDF: shows where [line] of [path] was typeset.
  Future<void> showInPdf(String path, int line) async {
    final main = mainFile;
    if (main == null) return;
    try {
      final spot = await api.synctexForward(root, main, path, line);
      if (spot == null) {
        notify(
          const Notice(
            NoticeKind.info,
            'This line isn’t in the PDF',
            body: 'Compile first, or the main document doesn’t include this file.',
          ),
        );
        return;
      }
      pdfSpot = spot;
      show(Panel.pdf);
    } catch (e) {
      notify(Notice.error(e));
    }
  }

  /// PDF → source: opens the line behind a point on [page] (big points from
  /// the page's top-left corner).
  Future<void> showInSource(int page, double x, double y) async {
    final main = mainFile;
    if (main == null) return;
    try {
      final spot = await api.synctexBackward(root, main, page, x, y);
      if (spot != null) await openFile(spot.file, line: spot.line);
    } catch (e) {
      notify(Notice.error(e));
    }
  }

  // ---------- Files ----------

  Future<void> refreshTree() => guard(() async {
    tree = await api.readTree(root);
    _changed();
  });

  Future<void> _scanRefs() async {
    try {
      _refs = await api.scanRefs(root);
      _editor?.setRefs(_refs);
    } catch (_) {
      // Completions for labels and citations are a convenience.
    }
  }

  Future<void> createFile(String path, {bool dir = false}) async {
    final ok = await guard(() => dir ? api.createDir(root, path) : api.createFile(root, path));
    await refreshTree();
    if (ok && !dir) await openFile(path);
  }

  Future<void> rename(String from, String to) async {
    await saveAll(quiet: true);
    final ok = await guard(() => api.renamePath(root, from, to));
    if (ok) {
      // A file, or files inside a renamed folder.
      for (final path in files.keys.where((p) => p == from || p.startsWith('$from/')).toList()) {
        final moved = to + path.substring(from.length);
        files[moved] = files.remove(path)!..path = moved;
        _editor?.rename(path, moved);
        if (active == path) active = moved;
      }
      if (mainFile == from) await setMainFile(to);
    }
    await refreshTree();
  }

  /// Moves a file or folder to the trash.
  Future<void> trash(String path) async {
    final ok = await guard(() => api.trashPath(root, path));
    if (ok) {
      for (final open in files.keys.where((p) => p == path || p.startsWith('$path/')).toList()) {
        closeFile(open);
      }
    }
    await refreshTree();
  }

  /// Copies files picked on the device into folder [dir] of the project.
  Future<void> importFiles(String dir, List<String> sources) async {
    await guard(() async {
      final added = await api.importFiles(root, dir, sources);
      notify(Notice(NoticeKind.success, added.length == 1 ? 'Added ${added.first}' : 'Added ${added.length} files'));
    });
    await refreshTree();
  }

  Future<void> setMainFile(String path) async {
    final ok = await guard(() => api.saveProjectSettings(root, info.settings..['mainFile'] = path));
    if (!ok) return;
    mainFile = path;
    _changed();
    unawaited(_sendPreamble());
  }

  // ---------- Git ----------

  /// What a pull, push or fetch is doing right now; null when idle.
  String? gitBusy;
  String? gitProgress;

  Future<void> refreshGit() async {
    try {
      git = await api.gitStatus(root);
      _changed();
    } catch (e) {
      notify(Notice.error(e));
    }
  }

  /// Runs a Git operation with a busy label, then reads the status again.
  Future<bool> gitRun(String label, Future<void> Function() action) async {
    if (gitBusy != null) return false;
    gitBusy = label;
    gitProgress = null;
    _changed();
    final progress = api.events.where((e) => e.name == 'git://progress').listen((e) {
      gitProgress = asMap(e.payload)['line'] as String?;
      _changed();
    });
    try {
      await saveAll(quiet: true);
      await action();
      return true;
    } on AppError catch (e) {
      // The user closed the sign-in dialog: nothing to explain.
      if (e.code != 'gitSignIn') notify(Notice.error(e));
      return false;
    } catch (e) {
      notify(Notice.error(e));
      return false;
    } finally {
      unawaited(progress.cancel());
      gitBusy = null;
      gitProgress = null;
      await refreshGit();
      await refreshTree();
    }
  }

  Future<void> gitCommit(String message) => gitRun('Committing', () async {
    final commit = await api.gitCommit(root, message);
    notify(Notice(NoticeKind.success, 'Committed “${commit.subject}”'));
  });

  Future<void> gitPull() => gitRun('Pulling', () async {
    final pulled = await api.gitPull(root);
    if (pulled.conflicts.isNotEmpty) {
      notify(
        Notice(
          NoticeKind.error,
          'Git: ${pulled.conflicts.length} file${pulled.conflicts.length == 1 ? '' : 's'} with conflicts',
          body: 'Both sides changed the same lines. Choose a version for each file in the Git panel, or stop the merge.',
        ),
      );
    } else {
      notify(Notice(NoticeKind.success, pulled.updated ? 'Pulled the latest changes' : 'Already up to date'));
    }
  });

  Future<void> gitPush() => gitRun('Pushing', () async {
    await api.gitPush(root);
    notify(const Notice(NoticeKind.success, 'Pushed'));
  });

  Future<void> gitFetch() => gitRun('Checking the remote', () async => git = await api.gitFetch(root, quiet: false));
}
