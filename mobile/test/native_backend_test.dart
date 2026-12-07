// The real Rust core, loaded through dart:ffi on the machine that runs the
// tests. Build it first: `cargo build -p kerntex-ffi` in src-tauri (CI does;
// without the library these tests are skipped, not failed).

import 'dart:ffi';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:kerntex_mobile/backend/api.dart';
import 'package:kerntex_mobile/backend/backend.dart';
import 'package:kerntex_mobile/backend/models.dart';
import 'package:kerntex_mobile/backend/native_backend.dart';
import 'package:kerntex_mobile/state/workspace.dart';
import 'package:path/path.dart' as p;

String? _library() {
  final fromEnv = Platform.environment['KERNTEX_FFI_LIB'];
  if (fromEnv != null) return fromEnv;
  for (final profile in ['debug', 'release']) {
    final file = File(p.join('..', 'src-tauri', 'target', profile, NativeBackend.libraryName));
    if (file.existsSync()) return file.absolute.path;
  }
  return null;
}

void main() {
  final library = _library();
  final skip = library == null ? 'kerntex_ffi isn’t built (cargo build -p kerntex-ffi)' : null;

  late Directory dir;
  late NativeBackend backend;
  late Api api;

  setUpAll(() {
    if (library == null) return;
    dir = Directory.systemTemp.createTempSync('kerntex-flutter-');
    backend = NativeBackend.start(
      projects: p.join(dir.path, 'projects'),
      data: p.join(dir.path, 'data'),
      cache: p.join(dir.path, 'cache'),
      library: DynamicLibrary.open(library),
    );
    api = Api(backend);
  });

  tearDownAll(() {
    if (library == null) return;
    backend.close();
    try {
      dir.deleteSync(recursive: true);
    } catch (_) {
      // Windows may still hold the PDF open; the temp folder is cleaned by the system.
    }
  });

  test('a Typst project from a template compiles to a PDF', () async {
    final info = await api.platformInfo();
    expect(info.projectsDir, p.join(dir.path, 'projects'));
    expect(info.version, isNotEmpty);

    final root = await api.newProject('Paper', Template.typstArticle);
    expect((await api.listProjects()).single.kind, 'typst');
    final project = await api.openProject(root);
    final main = project.mainFile!;

    final stages = <String>[];
    final sub = api.events
        .where((e) => e.name == 'compile://progress')
        .listen((e) => stages.add(Progress.fromJson(asMap(e.payload)).stage));
    final result = await api.compile(root: root, mainFile: main, engine: 'tectonic', flavor: 'xelatex');
    await sub.cancel();

    expect(result.ok, isTrue, reason: result.diagnostics.map((d) => d.message).join('\n'));
    expect(stages, isNotEmpty, reason: 'progress events arrive through the callback');
    final pdf = await api.pdfPath(root, main);
    expect(File(pdf!).readAsBytesSync().take(4), '%PDF'.codeUnits);
  }, skip: skip);

  test('the content tag is the core’s: saving is refused only after a change on disk', () async {
    final root = await api.newProject('Tags', Template.typstBlank);
    const path = 'umlauts.typ';
    await api.createFile(root, path);

    // Not ASCII: the tag counts UTF-8 bytes, like Rust.
    const first = 'Größe: 12 pt — ✓ 😀\n';
    await api.writeFile(root, path, first, contentTag(''));
    expect(await api.readFile(root, path), first);
    await api.writeFile(root, path, 'second\n', contentTag(first));

    await expectLater(
      api.writeFile(root, path, 'third\n', contentTag(first)),
      throwsA(isA<AppError>().having((e) => e.code, 'code', 'changedOnDisk').having((e) => e.hint, 'hint', isNotNull)),
    );
    expect(await api.readFile(root, path), 'second\n');
  }, skip: skip);

  test('errors keep their source, and unknown commands don’t crash', () async {
    await expectLater(
      api.openProject(p.join(dir.path, 'nowhere')),
      throwsA(isA<AppError>().having((e) => e.source, 'source', 'fileSystem')),
    );
    await expectLater(
      backend.call('no_such_command'),
      throwsA(isA<AppError>().having((e) => e.title, 'title', contains('no_such_command'))),
    );
  }, skip: skip);

  test('Git status of a fresh project', () async {
    final root = await api.newProject('Versions', Template.blank);
    final status = await api.gitStatus(root);
    expect(status.repo, isFalse);
  }, skip: skip);
}
