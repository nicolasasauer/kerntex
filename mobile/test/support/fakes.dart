import 'dart:async';

import 'package:flutter/material.dart';
import 'package:kerntex_mobile/app.dart';
import 'package:kerntex_mobile/backend/api.dart';
import 'package:kerntex_mobile/backend/backend.dart';
import 'package:kerntex_mobile/backend/models.dart';
import 'package:kerntex_mobile/state/settings.dart';
import 'package:kerntex_mobile/state/workspace.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// The core, in memory: projects are maps of path → text. Only what the
/// shell calls is there; an unknown command fails the test.
class FakeBackend implements Backend {
  /// Project root → its files.
  final projects = <String, Map<String, String>>{};

  /// Every call, as "command" (to check what the shell asked for).
  final calls = <String>[];
  final _events = StreamController<BackendEvent>.broadcast(sync: true);

  /// What the next compile reports.
  List<Map<String, Object?>> diagnostics = [];

  /// Git state of every project.
  Map<String, Object?> git = {'gitVersion': 'git version 2.47.0', 'repo': false, 'changes': <Object?>[]};

  /// Makes the next call of this command fail.
  final failNext = <String, AppError>{};

  void emit(String event, Object? payload) => _events.add(BackendEvent(event, payload));

  @override
  Stream<BackendEvent> get events => _events.stream;

  List<Map<String, Object?>> _tree(Map<String, String> files) => [
    for (final path in files.keys.toList()..sort())
      {'name': path.split('/').last, 'path': path, 'isDir': false, 'generated': false, 'children': <Object?>[]},
  ];

  String? _main(Map<String, String> files) => files.keys.where((f) => f.endsWith('.tex') || f.endsWith('.typ')).firstOrNull;

  @override
  Future<Object?> call(String command, [Map<String, Object?> args = const {}]) async {
    calls.add(command);
    final failure = failNext.remove(command);
    if (failure != null) throw failure;
    final root = (args['root'] ?? (args['request'] as Map?)?['root']) as String?;
    final files = projects[root];
    switch (command) {
      case 'platform_info':
        return {'mobile': true, 'projectsDir': '/projects', 'managesGitLogins': true, 'githubSignIn': true, 'version': '0.0.0-test'};
      case 'detect_engines':
        return {
          'tectonic': '/lib/libtectonic.so',
          'tectonicVersion': 'Tectonic 0.17.0',
          'tectonicCacheReady': true,
          'typstVersion': '0.15.1',
        };
      case 'list_projects':
        return [
          for (final p in projects.entries)
            {
              'root': p.key,
              'name': p.key.split('/').last,
              'kind': p.value.keys.any((f) => f.endsWith('.typ')) ? 'typst' : 'latex',
              'modified': 1700000000,
              'git': false,
            },
        ];
      case 'new_project':
        final path = '/projects/${args['name']}';
        final typst = (args['template'] as String).startsWith('typst');
        projects[path] = {
          typst ? 'main.typ' : 'main.tex': typst ? '= Title\n' : '\\documentclass{article}\n\\begin{document}\nHello\n\\end{document}\n',
        };
        return path;
      case 'delete_project':
        projects.remove(root);
        return null;
      case 'open_project':
        return {
          'root': root,
          'name': root!.split('/').last,
          'tree': _tree(files!),
          'mainFile': _main(files),
          'settings': {'version': 1},
          'hints': {'flavor': null, 'hasLatexmkrc': false},
        };
      case 'read_tree':
        return _tree(files!);
      case 'read_file':
        final text = files![args['path']];
        if (text == null) throw const AppError(source: 'fileSystem', title: 'Couldn’t open the file', hint: 'It doesn’t exist.');
        return text;
      case 'write_file':
        final path = args['path'] as String;
        final expected = args['expected'] as String?;
        if (expected != null && files![path] != null && contentTag(files[path]!) != expected) {
          throw const AppError(source: 'fileSystem', title: 'The file was changed outside KernTeX', code: 'changedOnDisk');
        }
        files![path] = args['content'] as String;
        return null;
      case 'create_file':
        files![args['path'] as String] = '';
        return null;
      case 'rename_path':
        files![args['to'] as String] = files.remove(args['from'])!;
        return null;
      case 'trash_path':
        files!.remove(args['path']);
        return null;
      case 'save_project_settings':
      case 'watch_project':
      case 'unwatch_project':
      case 'cancel_compile':
      case 'git_cancel':
        return null;
      case 'scan_refs':
        return {'labels': <Object?>[], 'citations': <Object?>[], 'cited': <Object?>[]};
      case 'pdf_path':
        return null;
      case 'compile':
        emit('compile://progress', {'stage': 'Typesetting', 'detail': null, 'elapsedMs': 120});
        final errors = diagnostics.any((d) => d['severity'] == 'error');
        return {
          'ok': !errors,
          'canceled': false,
          'pdfPath': errors ? null : '$root/.kerntex/out/main.pdf',
          'diagnostics': diagnostics,
          'durationMs': 800,
          'log': 'This is the raw log.',
          'engineLabel': 'Tectonic',
          'details': <String, Object?>{},
        };
      case 'git_status':
        return git;
      case 'git_init':
        git = {
          ...git,
          'repo': true,
          'branch': 'main',
          'hasCommits': false,
          'identity': {'name': 'Ada', 'email': 'ada@example.org'},
        };
        return null;
      case 'git_commit':
        git = {...git, 'changes': <Object?>[], 'hasCommits': true};
        return {'hash': 'abc1234', 'subject': args['message'], 'time': 1700000000};
      default:
        throw StateError('FakeBackend has no command "$command"');
    }
  }
}

/// The editor as a plain text field, with the bridge the workspace talks to.
class FakeEditor extends StatefulWidget {
  const FakeEditor(this.workspace, {super.key});
  final Workspace workspace;

  /// The editor on screen, to type into and to see what it was asked.
  static FakeEditorState? current;

  @override
  State<FakeEditor> createState() => FakeEditorState();
}

class FakeEditorState extends State<FakeEditor> implements EditorBridge {
  final texts = <String, String>{};
  String? shown;
  int? line;
  List<Diagnostic> diagnostics = const [];
  final packages = <String>[];

  @override
  void initState() {
    super.initState();
    FakeEditor.current = this;
    // Like the WebView, the editor is ready a moment after it is built.
    scheduleMicrotask(() {
      if (mounted) widget.workspace.attachEditor(this);
    });
  }

  @override
  void dispose() {
    widget.workspace.detachEditor(this);
    if (FakeEditor.current == this) FakeEditor.current = null;
    super.dispose();
  }

  /// The user types: replaces the shown file's text.
  void type(String text) {
    texts[shown!] = text;
    widget.workspace.onEdited(shown!);
    setState(() {});
  }

  @override
  void open(String path, String text) => setState(() {
    shown = path;
    texts.putIfAbsent(path, () => text);
  });

  @override
  void close(String path) => texts.remove(path);

  @override
  void rename(String from, String to) {
    final text = texts.remove(from);
    if (text != null) texts[to] = text;
    if (shown == from) shown = to;
  }

  @override
  Future<String?> text(String path) async => texts[path];

  @override
  void reload(String path, String text) => setState(() => texts[path] = text);

  @override
  void gotoLine(int line, [int? column, int? endColumn]) => this.line = line;

  @override
  void setDiagnostics(List<Diagnostic> diagnostics) => this.diagnostics = diagnostics;

  @override
  void setRefs(Object? refs) {}

  @override
  void setPreamble(String? text) {}

  @override
  void addPackage(String pkg) => packages.add(pkg);

  @override
  Widget build(BuildContext context) => Text(shown == null ? '' : texts[shown] ?? '', key: const Key('editor'));
}

/// The app around a [FakeBackend], with plain widgets for the platform views.
Future<KernApp> testApp(FakeBackend backend) async {
  SharedPreferences.setMockInitialValues({});
  final api = Api(backend);
  return KernApp(
    api: api,
    settings: await Settings.load(),
    platform: await api.platformInfo(),
    editorBuilder: FakeEditor.new,
    pdfBuilder: (workspace, path) => Text('PDF $path', key: const Key('pdf')),
  );
}
