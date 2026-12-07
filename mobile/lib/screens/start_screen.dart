import 'dart:async';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';

import '../app.dart';
import '../backend/models.dart';
import '../theme.dart';
import '../widgets/common.dart';
import 'settings_screen.dart';
import 'workspace_screen.dart';

/// The projects in the app, and the ways to get one: new from a template,
/// cloned from Git, or imported from a ZIP (an Overleaf download).
class StartScreen extends StatefulWidget {
  const StartScreen({super.key});

  @override
  State<StartScreen> createState() => _StartScreenState();
}

class _StartScreenState extends State<StartScreen> {
  List<ProjectEntry>? _projects;
  EngineStatus? _engines;

  /// The project that is opening or being created, for its spinner.
  String? _busy;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_projects == null) _load();
  }

  Future<void> _load() async {
    final api = AppScope.of(context).api;
    final projects = await guarded(context, api.listProjects);
    if (!mounted) return;
    setState(() => _projects = projects ?? const []);
    _engines ??= await guarded(context, api.detectEngines);
    if (mounted) setState(() {});
  }

  Future<void> _open(String root) async {
    if (_busy != null) return;
    setState(() => _busy = root);
    final info = await guarded(context, () => AppScope.of(context).api.openProject(root));
    if (!mounted) return;
    setState(() => _busy = null);
    if (info == null) return;
    await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => WorkspaceScreen(info: info)));
    if (mounted) await _load();
  }

  /// Runs something that results in a project folder, then opens it.
  Future<void> _create(String label, Future<String> Function() make) async {
    if (_busy != null) return;
    setState(() => _busy = label);
    final root = await guarded(context, make);
    if (!mounted) return;
    setState(() => _busy = null);
    if (root != null) await _open(root);
  }

  Future<void> _newProject() async {
    final choice = await showModalBottomSheet<(String, Template)>(
      context: context,
      isScrollControlled: true,
      builder: (_) => const _NewProjectSheet(),
    );
    if (choice == null || !mounted) return;
    await _create('new', () => AppScope.of(context).api.newProject(choice.$1, choice.$2));
  }

  Future<void> _importZip() async {
    final picked = await guarded(context, () => FilePicker.pickFiles(type: FileType.custom, allowedExtensions: ['zip']));
    final path = picked?.firstOrNull?.path;
    if (path == null || !mounted) return;
    await _create('zip', () => AppScope.of(context).api.importZip(path));
  }

  Future<void> _clone() async {
    final url = await promptText(
      context,
      title: 'Clone from Git',
      label: 'Repository URL',
      hint: 'For example https://github.com/you/thesis.git. Private repositories ask for a sign-in.',
      action: 'Clone',
      keyboard: TextInputType.url,
    );
    if (url == null || !mounted) return;
    final root = await showDialog<String>(
      context: context,
      barrierDismissible: false,
      builder: (_) => _CloneDialog(url: url),
    );
    if (root != null && mounted) await _open(root);
  }

  Future<void> _delete(ProjectEntry p) async {
    final sure = await confirm(
      context,
      title: 'Delete “${p.name}”?',
      body: 'The project and all its files are removed from this device.${p.git ? ' Changes that weren’t pushed are lost.' : ''}',
      action: 'Delete',
      danger: true,
    );
    if (!sure || !mounted) return;
    await guarded(context, () => AppScope.of(context).api.deleteProject(p.root));
    if (mounted) await _load();
  }

  void _add() {
    final api = AppScope.of(context).api;
    showModalBottomSheet<void>(
      context: context,
      builder: (sheet) {
        Widget item(IconData icon, String title, String subtitle, VoidCallback run) => ListTile(
          leading: Icon(icon),
          title: Text(title),
          subtitle: Text(subtitle),
          onTap: () {
            Navigator.pop(sheet);
            run();
          },
        );
        return SafeArea(
          child: ListView(
            shrinkWrap: true,
            children: [
              item(Icons.note_add_outlined, 'New project', 'From a LaTeX or Typst template', _newProject),
              item(Icons.cloud_download_outlined, 'Clone from Git', 'GitHub, GitLab, Overleaf …', _clone),
              item(Icons.folder_zip_outlined, 'Import ZIP', 'For example an Overleaf download', _importZip),
              const Divider(),
              item(
                Icons.school_outlined,
                'LaTeX tour',
                'An example project that explains itself',
                () => _create('tour', api.welcomeProject),
              ),
              item(Icons.school_outlined, 'Typst tour', 'The same for Typst', () => _create('tour', () => api.welcomeProject(typst: true))),
            ],
          ),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    final projects = _projects;
    final noTex = _engines != null && _engines!.tectonic == null;
    return Scaffold(
      appBar: AppBar(
        title: const Text('KernTeX'),
        actions: [
          IconButton(
            tooltip: 'Settings',
            icon: const Icon(Icons.settings_outlined),
            onPressed: () => Navigator.push(context, MaterialPageRoute<void>(builder: (_) => const SettingsScreen())),
          ),
        ],
        bottom: _busy == null ? null : const PreferredSize(preferredSize: Size.fromHeight(3), child: LinearProgressIndicator(minHeight: 3)),
      ),
      floatingActionButton: FloatingActionButton.extended(onPressed: _add, icon: const Icon(Icons.add), label: const Text('Project')),
      body: projects == null
          ? const Center(child: CircularProgressIndicator())
          : RefreshIndicator(
              onRefresh: _load,
              child: projects.isEmpty
                  ? LayoutBuilder(
                      builder: (context, box) => SingleChildScrollView(
                        physics: const AlwaysScrollableScrollPhysics(),
                        child: SizedBox(
                          height: box.maxHeight,
                          child: EmptyState(
                            icon: Icons.description_outlined,
                            title: 'No projects yet',
                            body: 'Start from a template, clone a Git repository or import a ZIP. Projects are stored on this device.',
                            action: FilledButton.icon(
                              onPressed: () => _create('tour', AppScope.of(context).api.welcomeProject),
                              icon: const Icon(Icons.school_outlined),
                              label: const Text('Take the tour'),
                            ),
                          ),
                        ),
                      ),
                    )
                  : ListView.separated(
                      padding: const EdgeInsets.fromLTRB(12, 12, 12, 96),
                      itemCount: projects.length + (noTex ? 1 : 0),
                      separatorBuilder: (_, _) => const SizedBox(height: 8),
                      itemBuilder: (context, i) {
                        if (noTex && i == 0) {
                          return Card(
                            color: c.warningSoft,
                            child: ListTile(
                              leading: Icon(Icons.warning_amber_outlined, color: c.warning),
                              title: const Text('This build has no LaTeX engine'),
                              subtitle: const Text('Typst projects compile. LaTeX needs the bundled Tectonic (docs/android.md).'),
                            ),
                          );
                        }
                        final p = projects[i - (noTex ? 1 : 0)];
                        return Card(
                          clipBehavior: Clip.antiAlias,
                          child: ListTile(
                            onTap: () => _open(p.root),
                            leading: _KindBadge(p.kind),
                            title: Text(p.name, maxLines: 1, overflow: TextOverflow.ellipsis),
                            subtitle: Text('Changed ${timeAgo(p.modified)}${p.git ? ' · Git' : ''}'),
                            trailing: _busy == p.root
                                ? const SizedBox.square(dimension: 20, child: CircularProgressIndicator(strokeWidth: 2))
                                : PopupMenuButton<void>(
                                    tooltip: 'More',
                                    itemBuilder: (_) => [PopupMenuItem(onTap: () => _delete(p), child: const Text('Delete project'))],
                                  ),
                          ),
                        );
                      },
                    ),
            ),
    );
  }
}

class _KindBadge extends StatelessWidget {
  const _KindBadge(this.kind);
  final String kind;

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    final label = switch (kind) {
      'latex' => 'TeX',
      'typst' => 'typ',
      _ => '…',
    };
    return Container(
      width: 40,
      height: 40,
      alignment: Alignment.center,
      decoration: BoxDecoration(color: c.accentSoft, borderRadius: BorderRadius.circular(8)),
      child: Text(
        label,
        style: TextStyle(color: c.accent, fontWeight: FontWeight.w700, fontSize: 13),
      ),
    );
  }
}

class _NewProjectSheet extends StatefulWidget {
  const _NewProjectSheet();

  @override
  State<_NewProjectSheet> createState() => _NewProjectSheetState();
}

class _NewProjectSheetState extends State<_NewProjectSheet> {
  final _name = TextEditingController();
  Template _template = Template.article;

  void _submit() {
    final name = _name.text.trim();
    if (name.isNotEmpty) Navigator.pop(context, (name, _template));
  }

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    return Padding(
      padding: EdgeInsets.fromLTRB(16, 0, 16, 16 + MediaQuery.viewInsetsOf(context).bottom),
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text('New project', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w600)),
            const SizedBox(height: 12),
            TextField(
              controller: _name,
              autofocus: true,
              textCapitalization: TextCapitalization.sentences,
              decoration: const InputDecoration(labelText: 'Name'),
              onChanged: (_) => setState(() {}),
              onSubmitted: (_) => _submit(),
            ),
            for (final language in const ['LaTeX', 'Typst']) ...[
              Padding(
                padding: const EdgeInsets.only(top: 14, bottom: 6),
                child: Text(
                  language,
                  style: TextStyle(color: c.textMuted, fontWeight: FontWeight.w600, fontSize: 13),
                ),
              ),
              Wrap(
                spacing: 8,
                runSpacing: 4,
                children: [
                  for (final t in Template.values.where((t) => t.language == language))
                    ChoiceChip(label: Text(t.label), selected: _template == t, onSelected: (_) => setState(() => _template = t)),
                ],
              ),
            ],
            const SizedBox(height: 16),
            SizedBox(
              width: double.infinity,
              child: FilledButton(onPressed: _name.text.trim().isEmpty ? null : _submit, child: const Text('Create')),
            ),
          ],
        ),
      ),
    );
  }
}

/// Clones [url] and shows Git's progress; pops with the new project's folder.
class _CloneDialog extends StatefulWidget {
  const _CloneDialog({required this.url});
  final String url;

  @override
  State<_CloneDialog> createState() => _CloneDialogState();
}

class _CloneDialogState extends State<_CloneDialog> {
  String? _line;
  StreamSubscription<Object?>? _progress;
  bool _started = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) return;
    _started = true;
    final api = AppScope.of(context).api;
    _progress = api.events.where((e) => e.name == 'git://progress').listen((e) {
      if (mounted) setState(() => _line = asMap(e.payload)['line'] as String?);
    });
    api
        .gitClone(widget.url)
        .then(
          (root) {
            if (mounted) Navigator.pop(context, root);
          },
          onError: (Object e) {
            if (!mounted) return;
            Navigator.pop(context);
            showError(context, e);
          },
        );
  }

  @override
  void dispose() {
    _progress?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Cloning'),
    content: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(widget.url, style: TextStyle(color: context.kern.textMuted, fontSize: 13)),
        const SizedBox(height: 16),
        const LinearProgressIndicator(),
        const SizedBox(height: 10),
        Text(
          _line ?? 'Connecting …',
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
          style: const TextStyle(fontFamily: monoFont, fontSize: 12),
        ),
      ],
    ),
    actions: [TextButton(onPressed: () => AppScope.of(context).api.gitCancel(), child: const Text('Cancel'))],
  );
}
