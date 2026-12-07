import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:webview_flutter/webview_flutter.dart';

import '../backend/models.dart';
import '../state/workspace.dart';
import '../theme.dart';
import 'common.dart';

/// The editor: the desktop app's CodeMirror set-up in a WebView
/// (`src/embed/editor.ts`, built into `assets/editor/`). Everything else in
/// the shell is native; this page only edits text.
class EditorView extends StatefulWidget {
  const EditorView({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<EditorView> createState() => _EditorViewState();
}

class _EditorViewState extends State<EditorView> implements EditorBridge {
  late final WebViewController _web;
  bool _ready = false;

  /// Calls made before the page was ready.
  final _queue = <String>[];
  final _texts = <int, Completer<String?>>{};
  int _nextId = 1;
  Brightness? _brightness;

  Workspace get _ws => widget.workspace;

  @override
  void initState() {
    super.initState();
    _web = WebViewController()
      ..setJavaScriptMode(JavaScriptMode.unrestricted)
      ..setBackgroundColor(Colors.transparent)
      ..enableZoom(false)
      ..addJavaScriptChannel('KernTeXHost', onMessageReceived: (m) => _receive(m.message))
      // The page is the app's own asset; nothing else is ever loaded in it.
      ..setNavigationDelegate(
        NavigationDelegate(
          onNavigationRequest: (r) => r.url.startsWith('file://') ? NavigationDecision.navigate : NavigationDecision.prevent,
        ),
      )
      ..loadFlutterAsset('assets/editor/index.html');
    _ws.settings.addListener(_sendOptions);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final brightness = Theme.of(context).brightness;
    if (brightness != _brightness) {
      _brightness = brightness;
      _js('setTheme', [brightness.name]);
    }
  }

  @override
  void dispose() {
    _ws.settings.removeListener(_sendOptions);
    _ws.detachEditor(this);
    for (final c in _texts.values) {
      c.complete(null);
    }
    super.dispose();
  }

  void _js(String method, List<Object?> args) {
    final code = 'kerntex.$method(${args.map(jsonEncode).join(',')})';
    if (_ready) {
      _web.runJavaScript(code);
    } else {
      _queue.add(code);
    }
  }

  void _sendOptions() => _js('setOptions', [
    {'fontSize': _ws.settings.fontSize, 'wrap': _ws.settings.wrap},
  ]);

  void _receive(String message) {
    final Map<String, Object?> m;
    try {
      m = asMap(jsonDecode(message));
    } catch (_) {
      return;
    }
    switch (m['type']) {
      case 'ready':
        _ready = true;
        _sendOptions();
        for (final code in _queue) {
          _web.runJavaScript(code);
        }
        _queue.clear();
        _ws.attachEditor(this);
      case 'change':
        _ws.onEdited(m['path'] as String);
      case 'text':
        _texts.remove(m['id'])?.complete(m['text'] as String?);
      case 'save':
        _ws.compile();
      case 'showInPdf':
        _ws.showInPdf(m['path'] as String, (m['line'] as num).toInt());
      case 'addPackage':
        _ws.addPackage(m['pkg'] as String);
      case 'request':
        _spellCheck((m['id'] as num).toInt(), asMap(m['args']));
      case 'spellMenu':
        _spellMenu(asMap(m['word']));
    }
  }

  Future<void> _spellCheck(int id, Map<String, Object?> args) async {
    Object? result;
    if (_ws.settings.spellcheck) {
      try {
        final locale = ui.PlatformDispatcher.instance.locale.toLanguageTag();
        result = await _ws.api.spellCheck(_ws.root, args['path'] as String, args['text'] as String, _ws.mainFile, locale);
      } catch (_) {
        // Spell checking is a help: without it the text is just not underlined.
      }
    }
    if (mounted) _js('resolve', [id, result]);
  }

  /// Suggestions for a misspelled word, as a sheet.
  Future<void> _spellMenu(Map<String, Object?> word) async {
    final text = word['text'] as String;
    final suggestions = await guarded(context, () => _ws.api.spellSuggest(word['language'] as String, text)) ?? const [];
    if (!mounted) return;
    await showModalBottomSheet<void>(
      context: context,
      builder: (context) => SafeArea(
        child: ListView(
          shrinkWrap: true,
          children: [
            ListTile(
              dense: true,
              title: Text('“$text”', style: TextStyle(color: context.kern.textMuted)),
            ),
            if (suggestions.isEmpty) const ListTile(title: Text('No suggestions')),
            for (final s in suggestions.take(6))
              ListTile(
                title: Text(s),
                onTap: () {
                  _js('replaceRange', [word['from'], word['to'], s]);
                  Navigator.pop(context);
                },
              ),
            const Divider(),
            ListTile(
              leading: const Icon(Icons.bookmark_add_outlined),
              title: const Text('Add to the project’s dictionary'),
              onTap: () async {
                Navigator.pop(context);
                await _ws.guard(() => _ws.api.spellAddWord(_ws.root, text));
                _js('refreshSpelling', const []);
              },
            ),
          ],
        ),
      ),
    );
  }

  // ---------- EditorBridge ----------

  @override
  void open(String path, String text) => _js('open', [path, text]);

  @override
  void close(String path) => _js('close', [path]);

  @override
  void rename(String from, String to) => _js('rename', [from, to]);

  @override
  Future<String?> text(String path) {
    if (!_ready) return Future.value();
    final id = _nextId++;
    final completer = _texts[id] = Completer<String?>();
    _js('requestText', [id, path]);
    // A page that doesn't answer must not block saving forever.
    return completer.future.timeout(const Duration(seconds: 3), onTimeout: () => null);
  }

  @override
  void reload(String path, String text) => _js('reload', [path, text]);

  @override
  void gotoLine(int line, [int? column, int? endColumn]) => _js('gotoLine', [line, column, endColumn]);

  @override
  void setDiagnostics(List<Diagnostic> diagnostics) => _js('setDiagnostics', [
    [for (final d in diagnostics) d.json],
  ]);

  @override
  void setRefs(Object? refs) {
    if (refs != null) _js('setRefs', [refs]);
  }

  @override
  void setPreamble(String? text) => _js('setPreamble', [text]);

  @override
  void addPackage(String pkg) => _js('addPackage', [pkg]);

  @override
  Widget build(BuildContext context) {
    final keyboardOpen = MediaQuery.viewInsetsOf(context).bottom > 0;
    return ListenableBuilder(
      listenable: _ws,
      builder: (context, _) => Column(
        children: [
          Expanded(
            child: ColoredBox(
              color: context.kern.editorBg,
              child: WebViewWidget(controller: _web),
            ),
          ),
          if (keyboardOpen) KeyBar(typst: isTypst(_ws.active ?? ''), onKey: (k) => _js('key', [k]), onInsert: (k) => _js('insert', [k])),
        ],
      ),
    );
  }
}

/// A row of keys above the on-screen keyboard: the characters LaTeX and
/// Typst need all the time but phone keyboards hide.
class KeyBar extends StatelessWidget {
  const KeyBar({super.key, required this.typst, required this.onKey, required this.onInsert});

  final bool typst;

  /// "undo", "redo", "tab", "left" or "right".
  final void Function(String key) onKey;

  /// Text to insert; `|` marks where the cursor goes.
  final void Function(String text) onInsert;

  static const latexKeys = ['\\', '{|}', r'$|$', '[|]', '(|)', '_', '^', '&', '%', '~', r'\\', '#', '=', '*', '@', '<', '>', '"', "'"];
  static const typstKeys = ['#', '=', '*|*', '_|_', r'$|$', '[|]', '(|)', '{|}', '@', '<', '>', '-', '+', '/', '\\', '"', "'", '%'];

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    Widget key(String label, VoidCallback onTap, {IconData? icon, required String semantics}) => Padding(
      padding: const EdgeInsets.symmetric(horizontal: 2),
      child: Material(
        color: c.surface,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(6),
          side: BorderSide(color: c.border),
        ),
        child: InkWell(
          // Not focusable: the editor keeps the focus, and the keyboard stays open.
          canRequestFocus: false,
          borderRadius: BorderRadius.circular(6),
          onTap: onTap,
          child: Semantics(
            button: true,
            label: semantics,
            excludeSemantics: true,
            child: SizedBox(
              width: 40,
              height: 38,
              child: Center(
                child: icon != null
                    ? Icon(icon, size: 18, color: c.text)
                    : Text(
                        label,
                        style: TextStyle(fontFamily: monoFont, fontSize: 16, color: c.text),
                      ),
              ),
            ),
          ),
        ),
      ),
    );

    return Container(
      decoration: BoxDecoration(
        color: c.surface2,
        border: Border(top: BorderSide(color: c.border)),
      ),
      padding: const EdgeInsets.symmetric(vertical: 5),
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        padding: const EdgeInsets.symmetric(horizontal: 4),
        child: Row(
          children: [
            key('', () => onKey('undo'), icon: Icons.undo, semantics: 'Undo'),
            key('', () => onKey('redo'), icon: Icons.redo, semantics: 'Redo'),
            key('⇥', () => onKey('tab'), semantics: 'Accept suggestion or indent'),
            key('', () => onKey('left'), icon: Icons.arrow_back, semantics: 'Cursor left'),
            key('', () => onKey('right'), icon: Icons.arrow_forward, semantics: 'Cursor right'),
            Container(width: 1, height: 24, margin: const EdgeInsets.symmetric(horizontal: 6), color: c.border),
            for (final k in typst ? typstKeys : latexKeys)
              key(k.replaceAll('|', ''), () => onInsert(k), semantics: 'Insert ${k.replaceAll('|', '')}'),
          ],
        ),
      ),
    );
  }
}
