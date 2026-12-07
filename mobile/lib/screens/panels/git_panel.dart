import 'package:flutter/material.dart';

import '../../app.dart';
import '../../backend/models.dart';
import '../../state/workspace.dart';
import '../../theme.dart';
import '../../widgets/common.dart';
import '../git_logins_screen.dart';

/// Version control: what changed, commit, pull and push.
class GitPanel extends StatefulWidget {
  const GitPanel(this.ws, {super.key});
  final Workspace ws;

  @override
  State<GitPanel> createState() => _GitPanelState();
}

class _GitPanelState extends State<GitPanel> {
  final _message = TextEditingController();

  Workspace get ws => widget.ws;

  @override
  void dispose() {
    _message.dispose();
    super.dispose();
  }

  Future<void> _commit() async {
    final message = _message.text.trim();
    if (message.isEmpty) return;
    FocusScope.of(context).unfocus();
    if (await ws.gitRun('Committing', () async {
      final commit = await ws.api.gitCommit(ws.root, message);
      ws.notify(Notice(NoticeKind.success, 'Committed “${commit.subject}”'));
    })) {
      _message.clear();
    }
  }

  Future<void> _suggest() async {
    await ws.saveAll(quiet: true);
    await ws.guard(() async => _message.text = await ws.api.gitSuggestMessage(ws.root));
  }

  Future<void> _identity(GitStatus git) async {
    final name = await promptText(
      context,
      title: 'Your name',
      label: 'Name',
      initial: git.identityName ?? '',
      hint: 'Shown as the author of your commits.',
    );
    if (name == null || !mounted) return;
    final email = await promptText(
      context,
      title: 'Your email',
      label: 'Email',
      initial: git.identityEmail ?? '',
      keyboard: TextInputType.emailAddress,
      hint: 'Use the address of your GitHub or GitLab account so commits are linked to it.',
    );
    if (email == null) return;
    await ws.gitRun('Saving', () => ws.api.gitSetIdentity(ws.root, name, email));
  }

  Future<void> _remote(GitStatus git) async {
    final url = await promptText(
      context,
      title: 'Remote repository',
      label: 'URL',
      initial: git.remoteUrl ?? '',
      keyboard: TextInputType.url,
      hint: 'For example https://github.com/you/thesis.git. Create the (empty) repository there first.',
    );
    if (url != null) await ws.gitRun('Saving', () => ws.api.gitSetRemote(ws.root, url));
  }

  Future<void> _abortMerge() async {
    final sure = await confirm(
      context,
      title: 'Stop the merge?',
      body: 'Your files go back to how they were before the pull. The changes from the remote are not applied.',
      action: 'Stop the merge',
      danger: true,
    );
    if (sure) await ws.gitRun('Stopping the merge', () => ws.api.gitAbortMerge(ws.root));
  }

  Future<void> _diff(GitChange change) async {
    final diff = await guarded(context, () => ws.api.gitDiff(ws.root, change.path, change.oldPath));
    if (diff == null || !mounted) return;
    await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => _DiffScreen(change.path, diff)));
  }

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    final git = ws.git;
    if (git == null) return const Center(child: CircularProgressIndicator());
    if (git.gitVersion == null) {
      return const EmptyState(
        icon: Icons.commit,
        title: 'Git isn’t part of this build',
        body: 'Release builds bundle Git. For a local build see docs/android.md.',
      );
    }
    if (!git.repo) {
      return EmptyState(
        icon: Icons.commit,
        title: 'No version history yet',
        body: 'With Git you can go back to earlier versions and keep the project in sync with GitHub, GitLab or Overleaf.',
        action: FilledButton(
          onPressed: ws.gitBusy != null ? null : () => ws.gitRun('Starting', () => ws.api.gitInit(ws.root)),
          child: const Text('Start tracking changes'),
        ),
      );
    }
    final busy = ws.gitBusy != null;
    final scope = AppScope.of(context);
    return RefreshIndicator(
      onRefresh: ws.refreshGit,
      child: ListView(
        padding: const EdgeInsets.all(12),
        children: [
          Row(
            children: [
              Icon(Icons.account_tree_outlined, size: 18, color: c.textMuted),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  git.branch ?? 'No branch',
                  style: const TextStyle(fontWeight: FontWeight.w600),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              if (git.ahead > 0) _Count(Icons.arrow_upward, git.ahead, 'to push'),
              if (git.behind > 0) _Count(Icons.arrow_downward, git.behind, 'to pull'),
              if (scope.platform.managesGitLogins)
                IconButton(
                  tooltip: 'Git sign-ins',
                  icon: const Icon(Icons.key_outlined),
                  onPressed: () => Navigator.push(context, MaterialPageRoute<void>(builder: (_) => const GitLoginsScreen())),
                ),
            ],
          ),
          if (busy) ...[
            const SizedBox(height: 8),
            const LinearProgressIndicator(minHeight: 2),
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      '${ws.gitBusy}${ws.gitProgress == null ? ' …' : ' – ${ws.gitProgress}'}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(color: c.textMuted, fontSize: 12),
                    ),
                  ),
                  TextButton(onPressed: () => ws.guard(ws.api.gitCancel), child: const Text('Cancel')),
                ],
              ),
            ),
          ],
          const SizedBox(height: 8),
          if (git.remoteUrl == null)
            _Hint(
              icon: Icons.cloud_off_outlined,
              text: 'No remote yet: commits stay on this device.',
              action: 'Add remote',
              onTap: busy ? null : () => _remote(git),
            )
          else
            Row(
              children: [
                Expanded(
                  child: OutlinedButton.icon(
                    onPressed: busy ? null : ws.gitPull,
                    icon: const Icon(Icons.download, size: 18),
                    label: const Text('Pull'),
                  ),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: OutlinedButton.icon(
                    onPressed: busy ? null : ws.gitPush,
                    icon: const Icon(Icons.upload, size: 18),
                    label: const Text('Push'),
                  ),
                ),
                IconButton(tooltip: 'Check the remote for news', icon: const Icon(Icons.sync), onPressed: busy ? null : ws.gitFetch),
                IconButton(tooltip: 'Change the remote', icon: const Icon(Icons.link), onPressed: busy ? null : () => _remote(git)),
              ],
            ),
          if (!git.hasIdentity)
            _Hint(
              icon: Icons.person_outline,
              text: 'Git needs your name and email before the first commit.',
              action: 'Set them',
              onTap: busy ? null : () => _identity(git),
            ),
          if (git.merging)
            Card(
              color: c.warningSoft,
              margin: const EdgeInsets.only(top: 12),
              child: Padding(
                padding: const EdgeInsets.all(12),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      git.conflicts.isEmpty
                          ? 'A merge is waiting for its commit'
                          : 'Merge with ${git.conflicts.length} conflict${git.conflicts.length == 1 ? '' : 's'}',
                      style: const TextStyle(fontWeight: FontWeight.w600),
                    ),
                    const SizedBox(height: 4),
                    Text(
                      git.conflicts.isEmpty ? 'Commit to finish the merge.' : 'You and the remote changed the same lines. Open each file, keep the lines you want between the <<<<<<< and >>>>>>> markers, remove the markers, then commit. Or stop the merge.',
                      style: TextStyle(color: c.textMuted, fontSize: 13),
                    ),
                    for (final f in git.conflicts) TextButton(onPressed: () => ws.openFile(f.path), child: Text(f.path)),
                    Align(
                      alignment: Alignment.centerRight,
                      child: TextButton(
                        onPressed: busy ? null : _abortMerge,
                        child: Text('Stop the merge', style: TextStyle(color: c.danger)),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          const SizedBox(height: 16),
          Text(
            'Changes (${git.changes.length})',
            style: TextStyle(color: c.textMuted, fontWeight: FontWeight.w600, fontSize: 13),
          ),
          const SizedBox(height: 6),
          if (git.changes.isEmpty)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 12),
              child: Text('Everything is committed.', style: TextStyle(color: c.textMuted)),
            )
          else ...[
            Card(
              clipBehavior: Clip.antiAlias,
              child: Column(
                children: [
                  for (final change in git.changes)
                    ListTile(
                      dense: true,
                      onTap: () => _diff(change),
                      leading: _KindMark(change.kind),
                      title: Text(change.path, maxLines: 1, overflow: TextOverflow.ellipsis),
                      subtitle: change.oldPath == null ? null : Text('was ${change.oldPath}'),
                      trailing: const Icon(Icons.chevron_right, size: 18),
                    ),
                ],
              ),
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _message,
              minLines: 1,
              maxLines: 4,
              textCapitalization: TextCapitalization.sentences,
              decoration: InputDecoration(
                labelText: 'What did you change?',
                suffixIcon: IconButton(
                  tooltip: 'Suggest a message from the changes',
                  icon: const Icon(Icons.auto_awesome_outlined),
                  onPressed: _suggest,
                ),
              ),
              onChanged: (_) => setState(() {}),
            ),
            const SizedBox(height: 8),
            FilledButton(
              onPressed: busy || _message.text.trim().isEmpty || !git.hasIdentity ? null : _commit,
              child: Text('Commit ${git.changes.length} change${git.changes.length == 1 ? '' : 's'}'),
            ),
          ],
          if (git.lastCommit != null)
            Padding(
              padding: const EdgeInsets.only(top: 16),
              child: Text(
                'Last commit: ${git.lastCommit!.subject} (${timeAgo(git.lastCommit!.time)})',
                style: TextStyle(color: c.textMuted, fontSize: 13),
              ),
            ),
        ],
      ),
    );
  }
}

class _Count extends StatelessWidget {
  const _Count(this.icon, this.count, this.what);
  final IconData icon;
  final int count;
  final String what;

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    return Tooltip(
      message: '$count commit${count == 1 ? '' : 's'} $what',
      child: Padding(
        padding: const EdgeInsets.only(left: 8),
        child: Row(
          children: [
            Icon(icon, size: 14, color: c.textMuted),
            Text('$count', style: TextStyle(color: c.textMuted, fontSize: 13)),
          ],
        ),
      ),
    );
  }
}

class _Hint extends StatelessWidget {
  const _Hint({required this.icon, required this.text, required this.action, required this.onTap});
  final IconData icon;
  final String text;
  final String action;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    return Card(
      color: c.infoSoft,
      margin: const EdgeInsets.only(top: 8),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 4, 4, 4),
        child: Row(
          children: [
            Icon(icon, size: 18, color: c.info),
            const SizedBox(width: 10),
            Expanded(child: Text(text, style: const TextStyle(fontSize: 13))),
            TextButton(onPressed: onTap, child: Text(action)),
          ],
        ),
      ),
    );
  }
}

/// One letter for the kind of change, as Git tools show it.
class _KindMark extends StatelessWidget {
  const _KindMark(this.kind);
  final String kind;

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    final (letter, color) = switch (kind) {
      'added' || 'untracked' => ('A', c.success),
      'deleted' => ('D', c.danger),
      'renamed' => ('R', c.info),
      'conflicted' => ('!', c.warning),
      _ => ('M', c.accent),
    };
    return Tooltip(
      message: kind,
      child: SizedBox(
        width: 20,
        child: Text(
          letter,
          textAlign: TextAlign.center,
          style: TextStyle(color: color, fontWeight: FontWeight.w700, fontFamily: monoFont),
        ),
      ),
    );
  }
}

class _DiffScreen extends StatelessWidget {
  const _DiffScreen(this.path, this.diff);
  final String path;
  final String diff;

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    final lines = diff.split('\n');
    return Scaffold(
      appBar: AppBar(title: Text(path)),
      body: diff.trim().isEmpty
          ? const EmptyState(
              icon: Icons.difference_outlined,
              title: 'Nothing to compare',
              body: 'The file is new, binary, or only its mode changed.',
            )
          : ListView.builder(
              padding: const EdgeInsets.symmetric(vertical: 8),
              itemCount: lines.length,
              itemBuilder: (context, i) {
                final line = lines[i];
                final (color, bg) = switch (line) {
                  _ when line.startsWith('+') && !line.startsWith('+++') => (c.success, c.successSoft),
                  _ when line.startsWith('-') && !line.startsWith('---') => (c.danger, c.dangerSoft),
                  _ when line.startsWith('@@') => (c.info, c.infoSoft),
                  _ => (c.textMuted, null),
                };
                return Container(
                  color: bg,
                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 1),
                  child: Text(
                    line.isEmpty ? ' ' : line,
                    style: TextStyle(fontFamily: monoFont, fontSize: 12, height: 1.4, color: bg == null ? color : c.text),
                  ),
                );
              },
            ),
    );
  }
}
