// The shell's screens against an in-memory core: what the user sees and
// what the core is asked to do.

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kerntex_mobile/backend/backend.dart';
import 'package:kerntex_mobile/state/workspace.dart';

import 'support/fakes.dart';

const _phone = Size(390, 844);
const _tablet = Size(1280, 800);

void _size(WidgetTester tester, Size size) {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

Future<FakeBackend> _openProject(WidgetTester tester, {Size size = _phone, Map<String, String>? files}) async {
  _size(tester, size);
  final backend = FakeBackend()..projects['/projects/Thesis'] = files ?? {'main.tex': 'Hello\n', 'chapters/intro.tex': 'Intro\n'};
  await tester.pumpWidget(await testApp(backend));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Thesis'));
  await tester.pumpAndSettle();
  return backend;
}

void main() {
  testWidgets('the start screen explains itself when there is no project', (tester) async {
    _size(tester, _phone);
    await tester.pumpWidget(await testApp(FakeBackend()));
    await tester.pumpAndSettle();
    expect(find.text('No projects yet'), findsOneWidget);
    expect(find.text('Take the tour'), findsOneWidget);
  });

  testWidgets('a new project is created from a template and opens in the editor', (tester) async {
    _size(tester, _phone);
    final backend = FakeBackend();
    await tester.pumpWidget(await testApp(backend));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Project'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('New project'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Paper');
    await tester.tap(find.widgetWithText(ChoiceChip, 'Report').last);
    await tester.pump();
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();

    expect(backend.projects.keys, ['/projects/Paper']);
    expect(find.text('Paper'), findsOneWidget);
    expect(find.text('main.typ'), findsOneWidget, reason: 'the last “Report” chip is the Typst one');
    expect(FakeEditor.current!.shown, 'main.typ');
  });

  testWidgets('an error from the core is shown with its source and hint', (tester) async {
    _size(tester, _phone);
    final backend = FakeBackend()..projects['/projects/Thesis'] = {'main.tex': ''};
    await tester.pumpWidget(await testApp(backend));
    await tester.pumpAndSettle();
    backend.failNext['open_project'] = const AppError(
      source: 'fileSystem',
      title: 'Couldn’t open “Thesis”',
      hint: 'Check the folder permissions.',
    );
    await tester.tap(find.text('Thesis'));
    await tester.pumpAndSettle();
    expect(find.text('File system: Couldn’t open “Thesis”'), findsOneWidget);
    expect(find.text('Check the folder permissions.'), findsOneWidget);
  });

  testWidgets('edits are saved after a pause and when compiling', (tester) async {
    final backend = await _openProject(tester);
    expect(find.text('Hello\n'), findsOneWidget);

    FakeEditor.current!.type('Hello, world\n');
    await tester.pump();
    expect(find.text('main.tex •'), findsOneWidget, reason: 'unsaved changes are marked');
    expect(backend.projects['/projects/Thesis']!['main.tex'], 'Hello\n');

    await tester.pump(autosaveDelay);
    await tester.pumpAndSettle();
    expect(backend.projects['/projects/Thesis']!['main.tex'], 'Hello, world\n');
    expect(backend.calls, contains('compile'), reason: 'a quick document compiles after the autosave');
  });

  testWidgets('a failed build shows its problems; a tap jumps to the line', (tester) async {
    final backend = await _openProject(tester);
    backend.diagnostics = [
      {
        'severity': 'error',
        'source': 'LaTeX',
        'file': 'chapters/intro.tex',
        'line': 7,
        'message': 'Undefined control sequence',
        'hint': 'Check the spelling of the command.',
      },
      {'severity': 'warning', 'source': 'LaTeX', 'file': 'main.tex', 'line': 2, 'message': 'Overfull hbox', 'hint': null},
    ];
    await tester.tap(find.byTooltip('Save and compile'));
    await tester.pumpAndSettle();
    expect(find.text('Tectonic: 1 error'), findsOneWidget);

    await tester.tap(find.text('Problems'));
    await tester.pumpAndSettle();
    expect(find.text('Tectonic · 0.8 s · 1 error, 1 warning'), findsOneWidget);
    expect(find.text('Check the spelling of the command.'), findsOneWidget);

    await tester.tap(find.text('Undefined control sequence').first);
    await tester.pumpAndSettle();
    expect(FakeEditor.current!.shown, 'chapters/intro.tex');
    expect(FakeEditor.current!.line, 7);
    expect(FakeEditor.current!.diagnostics, hasLength(2), reason: 'the editor underlines them too');
  });

  testWidgets('a successful build offers the PDF', (tester) async {
    await _openProject(tester);
    await tester.tap(find.text('PDF'));
    await tester.pumpAndSettle();
    expect(find.text('No PDF yet'), findsOneWidget);

    await tester.tap(find.text('Compile'));
    await tester.pumpAndSettle();
    expect(find.text('PDF /projects/Thesis/.kerntex/out/main.pdf'), findsOneWidget);
  });

  testWidgets('a file that changed on disk is never overwritten without asking', (tester) async {
    final backend = await _openProject(tester);
    FakeEditor.current!.type('Mine\n');
    backend.projects['/projects/Thesis']!['main.tex'] = 'Theirs\n';
    await tester.pump(autosaveDelay);
    await tester.pumpAndSettle();

    expect(find.text('“main.tex” changed on disk'), findsOneWidget);
    expect(backend.projects['/projects/Thesis']!['main.tex'], 'Theirs\n');
    await tester.tap(find.text('Load from disk'));
    await tester.pumpAndSettle();
    expect(find.text('Theirs\n'), findsOneWidget);
    expect(find.text('main.tex •'), findsNothing);
  });

  testWidgets('files can be created, set as main file and deleted', (tester) async {
    final backend = await _openProject(tester);
    await tester.tap(find.text('Files'));
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('New file'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'appendix.tex');
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    expect(backend.projects['/projects/Thesis']!.keys, contains('appendix.tex'));
    expect(FakeEditor.current!.shown, 'appendix.tex');

    await tester.tap(find.text('Files'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Actions for appendix.tex'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Delete'));
    await tester.pumpAndSettle();
    expect(backend.projects['/projects/Thesis']!.keys, isNot(contains('appendix.tex')));
    expect(FakeEditor.current!.shown, isNot('appendix.tex'));
  });

  testWidgets('Git: start tracking, then commit', (tester) async {
    final backend = await _openProject(tester);
    await tester.tap(find.text('Git'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Start tracking changes'));
    await tester.pumpAndSettle();
    expect(find.text('main'), findsOneWidget);
    expect(find.text('Everything is committed.'), findsOneWidget);

    backend.git = {
      ...backend.git,
      'changes': [
        {'path': 'main.tex', 'oldPath': null, 'kind': 'modified'},
      ],
    };
    await tester.drag(find.text('Everything is committed.'), const Offset(0, 300));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Rewrite the introduction');
    await tester.pump();
    await tester.tap(find.text('Commit 1 change'));
    await tester.pumpAndSettle();
    expect(backend.calls, contains('git_commit'));
    expect(find.text('Committed “Rewrite the introduction”'), findsOneWidget);
  });

  testWidgets('on a tablet the panels sit side by side', (tester) async {
    await _openProject(tester, size: _tablet);
    expect(find.byType(NavigationBar), findsNothing);
    expect(find.text('chapters/intro.tex'.split('/').last), findsOneWidget, reason: 'the file tree is visible');
    expect(find.byKey(const Key('editor')), findsOneWidget);
    expect(find.text('No PDF yet'), findsOneWidget, reason: 'next to the editor, not behind a tab');
  });

  testWidgets('closing the project saves and returns to the list', (tester) async {
    final backend = await _openProject(tester);
    FakeEditor.current!.type('Last words\n');
    await tester.tap(find.byTooltip('Close project'));
    await tester.pumpAndSettle();
    expect(backend.projects['/projects/Thesis']!['main.tex'], 'Last words\n');
    expect(find.text('Thesis'), findsOneWidget);
    expect(backend.calls, contains('unwatch_project'));
  });
}
