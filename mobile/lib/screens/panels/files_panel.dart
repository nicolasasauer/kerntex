import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;

import '../../app.dart';
import '../../backend/models.dart';
import '../../state/workspace.dart';
import '../../theme.dart';
import '../../widgets/common.dart';

/// The project's file tree. Tap opens; a long press (or the ⋮ button) has
/// the actions: rename, delete, main file, new file or folder inside.
class FilesPanel extends StatefulWidget {
  const FilesPanel(this.ws, {super.key});
  final Workspace ws;

  @override
  State<FilesPanel> createState() => _FilesPanelState();
}

class _FilesPanelState extends State<FilesPanel> {
  /// Folders that are closed (all are open at first).
  final _collapsed = <String>{};

  Workspace get ws => widget.ws;

  void _open(FileNode node) {
    if (isImage(node.path) || isPdf(node.path)) {
      final file = p.joinAll([ws.root, ...node.path.split('/')]);
      Navigator.push(
        context,
        MaterialPageRoute<void>(
          builder: (_) => _Preview(name: node.name, path: file),
        ),
      );
    } else {
      ws.openFile(node.path);
    }
  }

  Future<void> _new(String dir, {required bool folder}) async {
    final name = await promptText(
      context,
      title: folder ? 'New folder' : 'New file',
      label: dir.isEmpty ? 'Name' : 'Name (in $dir)',
      initial: folder ? '' : 'untitled.tex',
      action: 'Create',
    );
    if (name != null) await ws.createFile(dir.isEmpty ? name : '$dir/$name', dir: folder);
  }

  Future<void> _addFiles(String dir) async {
    final picked = await guarded(context, FilePicker.pickFiles);
    final paths = [for (final f in picked ?? const <PlatformFile>[]) ?f.path];
    if (paths.isNotEmpty) await ws.importFiles(dir, paths);
  }

  Future<void> _rename(FileNode node) async {
    final name = await promptText(context, title: 'Rename', label: 'Name', initial: node.name, action: 'Rename');
    if (name == null || name == node.name) return;
    final dir = p.posix.dirname(node.path);
    await ws.rename(node.path, dir == '.' ? name : '$dir/$name');
  }

  Future<void> _delete(FileNode node) async {
    final sure = await confirm(
      context,
      title: 'Delete “${node.name}”?',
      body: node.isDir
          ? 'The folder and everything in it go to KernTeX’s trash, which is emptied after 30 days.'
          : 'The file goes to KernTeX’s trash, which is emptied after 30 days.',
      action: 'Delete',
      danger: true,
    );
    if (sure) await ws.trash(node.path);
  }

  void _menu(FileNode node) {
    final canBeMain = !node.isDir && RegExp(r'\.(tex|ltx|typ)$', caseSensitive: false).hasMatch(node.path);
    showModalBottomSheet<void>(
      context: context,
      builder: (sheet) {
        Widget item(IconData icon, String title, VoidCallback run, {Color? color}) => ListTile(
          leading: Icon(icon, color: color),
          title: Text(title, style: TextStyle(color: color)),
          onTap: () {
            Navigator.pop(sheet);
            run();
          },
        );
        return SafeArea(
          child: ListView(
            shrinkWrap: true,
            children: [
              ListTile(
                dense: true,
                title: Text(node.path, style: TextStyle(color: context.kern.textMuted)),
              ),
              if (node.isDir) ...[
                item(Icons.note_add_outlined, 'New file here', () => _new(node.path, folder: false)),
                item(Icons.create_new_folder_outlined, 'New folder here', () => _new(node.path, folder: true)),
                item(Icons.upload_file_outlined, 'Add files here', () => _addFiles(node.path)),
              ],
              if (canBeMain && ws.mainFile != node.path) item(Icons.star_outline, 'Set as main file', () => ws.setMainFile(node.path)),
              item(Icons.drive_file_rename_outline, 'Rename', () => _rename(node)),
              item(Icons.delete_outline, 'Delete', () => _delete(node), color: context.kern.danger),
            ],
          ),
        );
      },
    );
  }

  /// The visible rows: the tree, flattened, without the content of closed folders.
  List<(FileNode, int)> _rows(List<FileNode> nodes, [int depth = 0]) => [
    for (final n in nodes) ...[(n, depth), if (n.isDir && !_collapsed.contains(n.path)) ..._rows(n.children, depth + 1)],
  ];

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    final rows = _rows(ws.tree);
    return Column(
      children: [
        Container(
          decoration: BoxDecoration(
            border: Border(bottom: BorderSide(color: c.border)),
          ),
          padding: const EdgeInsets.symmetric(horizontal: 4),
          child: Row(
            children: [
              IconButton(tooltip: 'New file', icon: const Icon(Icons.note_add_outlined), onPressed: () => _new('', folder: false)),
              IconButton(
                tooltip: 'New folder',
                icon: const Icon(Icons.create_new_folder_outlined),
                onPressed: () => _new('', folder: true),
              ),
              IconButton(
                tooltip: 'Add files from this device',
                icon: const Icon(Icons.upload_file_outlined),
                onPressed: () => _addFiles(''),
              ),
              const Spacer(),
              IconButton(tooltip: 'Refresh', icon: const Icon(Icons.refresh), onPressed: ws.refreshTree),
            ],
          ),
        ),
        Expanded(
          child: rows.isEmpty
              ? const EmptyState(
                  icon: Icons.folder_open,
                  title: 'This project is empty',
                  body: 'Create a file or add one from this device.',
                )
              : ListView.builder(
                  itemCount: rows.length,
                  itemBuilder: (context, i) {
                    final (node, depth) = rows[i];
                    final active = node.path == ws.active;
                    final dirty = ws.files[node.path]?.dirty ?? false;
                    return InkWell(
                      onTap: node.isDir
                          ? () => setState(() => _collapsed.contains(node.path) ? _collapsed.remove(node.path) : _collapsed.add(node.path))
                          : () => _open(node),
                      onLongPress: () => _menu(node),
                      child: Container(
                        color: active ? c.accentSoft : null,
                        padding: EdgeInsets.only(left: 12.0 + depth * 18),
                        constraints: const BoxConstraints(minHeight: 46),
                        child: Row(
                          children: [
                            Icon(
                              node.isDir ? (_collapsed.contains(node.path) ? Icons.folder_outlined : Icons.folder_open) : _icon(node.path),
                              size: 20,
                              color: node.generated ? c.textFaint : c.textMuted,
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: Text(
                                '${node.name}${dirty ? ' •' : ''}',
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(color: node.generated ? c.textFaint : c.text, fontWeight: active ? FontWeight.w600 : null),
                              ),
                            ),
                            if (node.path == ws.mainFile)
                              Tooltip(
                                message: 'Main file',
                                child: Icon(Icons.star, size: 16, color: c.accent),
                              ),
                            IconButton(
                              tooltip: 'Actions for ${node.name}',
                              icon: const Icon(Icons.more_vert, size: 20),
                              onPressed: () => _menu(node),
                            ),
                          ],
                        ),
                      ),
                    );
                  },
                ),
        ),
      ],
    );
  }

  IconData _icon(String path) {
    if (isImage(path)) return Icons.image_outlined;
    if (isPdf(path)) return Icons.picture_as_pdf_outlined;
    if (path.toLowerCase().endsWith('.bib')) return Icons.menu_book_outlined;
    return Icons.description_outlined;
  }
}

/// An image or a PDF of the project, full screen.
class _Preview extends StatelessWidget {
  const _Preview({required this.name, required this.path});
  final String name;
  final String path;

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text(name)),
    backgroundColor: context.kern.pdfBg,
    body: isPdf(path)
        ? AppScope.of(context).pdfBuilder(null, path)
        : InteractiveViewer(
            maxScale: 8,
            child: Center(
              child: Image.file(
                File(path),
                errorBuilder: (_, error, _) =>
                    EmptyState(icon: Icons.broken_image_outlined, title: 'The image couldn’t be shown', body: '$error'),
              ),
            ),
          ),
  );
}
