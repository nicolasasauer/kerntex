import 'dart:async';

import 'package:flutter/material.dart';

import '../backend/backend.dart';
import '../state/workspace.dart';
import '../theme.dart';

/// Shows a [Notice] as a snack bar. Errors stay until dismissed and keep
/// their source, details and hint (DESIGN.md, rule 3).
void showNotice(BuildContext context, Notice notice) {
  final messenger = ScaffoldMessenger.maybeOf(context);
  if (messenger == null) return;
  final c = context.kern;
  final (color, icon) = switch (notice.kind) {
    NoticeKind.error => (c.danger, Icons.error_outline),
    NoticeKind.success => (c.success, Icons.check_circle_outline),
    NoticeKind.info => (c.info, Icons.info_outline),
  };
  final error = notice.kind == NoticeKind.error;
  messenger
    ..hideCurrentSnackBar()
    ..showSnackBar(
      SnackBar(
        backgroundColor: c.surface2,
        duration: Duration(seconds: error ? 12 : 4),
        showCloseIcon: error,
        closeIconColor: c.textMuted,
        action: notice.action == null
            ? null
            : SnackBarAction(label: notice.actionLabel ?? 'Show', textColor: c.accent, onPressed: notice.action!),
        content: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(icon, color: color, size: 20),
            const SizedBox(width: 10),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    notice.title,
                    style: TextStyle(color: c.text, fontWeight: FontWeight.w600),
                  ),
                  if (notice.body != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 4),
                      child: Text(
                        notice.body!,
                        maxLines: 8,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(color: c.textMuted, fontSize: 13),
                      ),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
}

void showError(BuildContext context, Object error) => showNotice(context, Notice.error(error));

/// Runs [action] and shows an error as a notice. Returns null if it failed.
Future<T?> guarded<T>(BuildContext context, Future<T> Function() action) async {
  try {
    return await action();
  } catch (e) {
    if (context.mounted) showError(context, e is AppError ? e : AppError.internal(e));
    return null;
  }
}

/// Shows a workspace's notices while the subtree is on screen.
class NoticeListener extends StatefulWidget {
  const NoticeListener({super.key, required this.notices, required this.child});

  final Stream<Notice> notices;
  final Widget child;

  @override
  State<NoticeListener> createState() => _NoticeListenerState();
}

class _NoticeListenerState extends State<NoticeListener> {
  late final StreamSubscription<Notice> _sub = widget.notices.listen((n) {
    if (mounted) showNotice(context, n);
  });

  @override
  void initState() {
    super.initState();
    _sub; // Start listening now, not at the first notice.
  }

  @override
  void dispose() {
    _sub.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

Future<bool> confirm(BuildContext context, {required String title, String? body, required String action, bool danger = false}) async {
  final c = context.kern;
  return await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(title),
          content: body == null ? null : Text(body),
          actions: [
            TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('Cancel')),
            FilledButton(
              style: danger ? FilledButton.styleFrom(backgroundColor: c.danger, foregroundColor: c.onAccent) : null,
              onPressed: () => Navigator.pop(context, true),
              child: Text(action),
            ),
          ],
        ),
      ) ??
      false;
}

/// Asks for one line of text. Null: canceled.
Future<String?> promptText(
  BuildContext context, {
  required String title,
  String? label,
  String initial = '',
  String action = 'OK',
  String? hint,
  TextInputType? keyboard,
}) {
  final controller = TextEditingController(text: initial)..selection = TextSelection(baseOffset: 0, extentOffset: initial.length);
  return showDialog<String>(
    context: context,
    builder: (context) {
      void submit() {
        final text = controller.text.trim();
        if (text.isNotEmpty) Navigator.pop(context, text);
      }

      return AlertDialog(
        title: Text(title),
        content: TextField(
          controller: controller,
          autofocus: true,
          autocorrect: false,
          keyboardType: keyboard,
          decoration: InputDecoration(labelText: label, helperText: hint, helperMaxLines: 3),
          onSubmitted: (_) => submit(),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context), child: const Text('Cancel')),
          FilledButton(onPressed: submit, child: Text(action)),
        ],
      );
    },
  );
}

/// A centered explanation for a panel that has nothing to show yet, with the
/// way forward.
class EmptyState extends StatelessWidget {
  const EmptyState({super.key, required this.icon, required this.title, this.body, this.action});

  final IconData icon;
  final String title;
  final String? body;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(32),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 40, color: c.textFaint),
            const SizedBox(height: 12),
            Text(
              title,
              textAlign: TextAlign.center,
              style: TextStyle(fontSize: 16, fontWeight: FontWeight.w600, color: c.text),
            ),
            if (body != null) ...[
              const SizedBox(height: 6),
              Text(
                body!,
                textAlign: TextAlign.center,
                style: TextStyle(color: c.textMuted),
              ),
            ],
            if (action != null) ...[const SizedBox(height: 16), action!],
          ],
        ),
      ),
    );
  }
}

/// "3 minutes ago", "yesterday", else the date.
String timeAgo(DateTime time, {DateTime? now}) {
  final d = (now ?? DateTime.now()).difference(time);
  if (d.inMinutes < 1) return 'just now';
  if (d.inMinutes < 60) return '${d.inMinutes} min ago';
  if (d.inHours < 24) return '${d.inHours} h ago';
  if (d.inDays == 1) return 'yesterday';
  if (d.inDays < 7) return '${d.inDays} days ago';
  return '${time.year}-${time.month.toString().padLeft(2, '0')}-${time.day.toString().padLeft(2, '0')}';
}
