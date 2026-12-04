import 'package:flutter/material.dart';

import '../../backend/models.dart';
import '../../state/workspace.dart';
import '../../theme.dart';
import '../../widgets/common.dart';

/// Errors and warnings of the last build. Each says where it came from,
/// where it is and how to fix it; a tap jumps to the line (DESIGN.md, rule 3).
class ProblemsPanel extends StatelessWidget {
  const ProblemsPanel(this.ws, {super.key});
  final Workspace ws;

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    final result = ws.result;
    if (result == null) {
      return EmptyState(
        icon: Icons.fact_check_outlined,
        title: 'Nothing compiled yet',
        body: 'Errors and warnings of the build appear here.',
        action: FilledButton.icon(
          onPressed: ws.compiling ? null : ws.compile,
          icon: const Icon(Icons.play_arrow),
          label: const Text('Compile'),
        ),
      );
    }
    return Column(
      children: [
        Container(
          decoration: BoxDecoration(
            border: Border(bottom: BorderSide(color: c.border)),
          ),
          padding: const EdgeInsets.fromLTRB(16, 4, 4, 4),
          child: Row(
            children: [
              Icon(result.ok ? Icons.check_circle_outline : Icons.error_outline, size: 18, color: result.ok ? c.success : c.danger),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  '${result.engineLabel} · ${(result.durationMs / 1000).toStringAsFixed(1)} s · '
                  '${result.errors} error${result.errors == 1 ? '' : 's'}, ${result.warnings} warning${result.warnings == 1 ? '' : 's'}',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: c.textMuted, fontSize: 13),
                ),
              ),
              TextButton(
                onPressed: () => Navigator.push(context, MaterialPageRoute<void>(builder: (_) => _RawLog(result.log))),
                child: const Text('Raw log'),
              ),
            ],
          ),
        ),
        Expanded(
          child: ws.diagnostics.isEmpty
              ? const EmptyState(icon: Icons.check_circle_outline, title: 'No problems', body: 'The last build had no errors or warnings.')
              : ListView.separated(
                  itemCount: ws.diagnostics.length,
                  separatorBuilder: (_, _) => const Divider(),
                  itemBuilder: (context, i) => _Problem(ws.diagnostics[i], onTap: () => ws.openDiagnostic(ws.diagnostics[i])),
                ),
        ),
      ],
    );
  }
}

class _Problem extends StatelessWidget {
  const _Problem(this.d, {required this.onTap});
  final Diagnostic d;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    final (color, _) = c.severity(d.severity);
    final where = d.file == null ? null : '${d.file}${d.line == null ? '' : ':${d.line}'}';
    return InkWell(
      onTap: d.file == null ? null : onTap,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 10, 16, 10),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.only(top: 2),
              child: Icon(
                switch (d.severity) {
                  'error' => Icons.error_outline,
                  'warning' => Icons.warning_amber_outlined,
                  _ => Icons.info_outline,
                },
                size: 18,
                color: color,
                semanticLabel: d.severity,
              ),
            ),
            const SizedBox(width: 10),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(d.message, style: TextStyle(color: c.text)),
                  const SizedBox(height: 3),
                  Text(
                    [d.source, ?where].join(' · '),
                    style: TextStyle(color: c.textMuted, fontSize: 12, fontFamily: monoFont),
                  ),
                  if (d.hint != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 6),
                      child: Text(d.hint!, style: TextStyle(color: c.textMuted, fontSize: 13)),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _RawLog extends StatelessWidget {
  const _RawLog(this.log);
  final String log;

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Raw log')),
    body: log.trim().isEmpty
        ? const EmptyState(icon: Icons.notes, title: 'The engine wrote no log')
        : Scrollbar(
            child: SingleChildScrollView(
              padding: const EdgeInsets.all(12),
              child: SelectableText(log, style: const TextStyle(fontFamily: monoFont, fontSize: 12, height: 1.4)),
            ),
          ),
  );
}
