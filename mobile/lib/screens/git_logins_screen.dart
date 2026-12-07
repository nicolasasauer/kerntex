import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app.dart';
import '../backend/models.dart';
import '../theme.dart';
import '../widgets/common.dart';

/// The Git sign-ins KernTeX keeps on this device (there is no system
/// credential manager): “Sign in with GitHub”, or a user name and access
/// token per server.
class GitLoginsScreen extends StatefulWidget {
  const GitLoginsScreen({super.key});

  @override
  State<GitLoginsScreen> createState() => _GitLoginsScreenState();
}

class _GitLoginsScreenState extends State<GitLoginsScreen> {
  List<GitLogin>? _logins;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_logins == null) _load();
  }

  Future<void> _load() async {
    final logins = await guarded(context, AppScope.of(context).api.gitLogins);
    if (mounted) setState(() => _logins = logins ?? const []);
  }

  Future<void> _github() async {
    final signedIn = await showDialog<bool>(context: context, barrierDismissible: false, builder: (_) => const _GithubDialog());
    if (signedIn == true && mounted) await _load();
  }

  Future<void> _token() async {
    final saved = await showDialog<bool>(context: context, builder: (_) => const _TokenDialog());
    if (saved == true && mounted) await _load();
  }

  Future<void> _remove(GitLogin login) async {
    final sure = await confirm(
      context,
      title: 'Remove the sign-in for ${login.host}?',
      body: 'Pull and push will ask for it again.',
      action: 'Remove',
      danger: true,
    );
    if (!sure || !mounted) return;
    await guarded(context, () => AppScope.of(context).api.gitRemoveLogin(login.host));
    if (mounted) await _load();
  }

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    final logins = _logins;
    final github = AppScope.of(context).platform.githubSignIn;
    return Scaffold(
      appBar: AppBar(title: const Text('Git sign-ins')),
      body: logins == null
          ? const Center(child: CircularProgressIndicator())
          : ListView(
              padding: const EdgeInsets.all(12),
              children: [
                Text(
                  'Sign-ins are stored in the app’s private storage on this device and are only sent to the server they belong to.',
                  style: TextStyle(color: c.textMuted, fontSize: 13),
                ),
                const SizedBox(height: 12),
                if (logins.isEmpty)
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: 12),
                    child: Text('No sign-ins yet.', style: TextStyle(color: c.textMuted)),
                  )
                else
                  Card(
                    child: Column(
                      children: [
                        for (final login in logins)
                          ListTile(
                            leading: const Icon(Icons.key_outlined),
                            title: Text(login.host),
                            subtitle: Text(login.username),
                            trailing: IconButton(
                              tooltip: 'Remove',
                              icon: const Icon(Icons.delete_outline),
                              onPressed: () => _remove(login),
                            ),
                          ),
                      ],
                    ),
                  ),
                const SizedBox(height: 16),
                if (github) FilledButton.icon(onPressed: _github, icon: const Icon(Icons.login), label: const Text('Sign in with GitHub')),
                const SizedBox(height: 8),
                OutlinedButton.icon(onPressed: _token, icon: const Icon(Icons.add), label: const Text('Add a user name and access token')),
              ],
            ),
    );
  }
}

/// “Sign in with GitHub”: shows the code, opens github.com and asks every
/// few seconds whether it was confirmed. Pops with true once signed in.
class _GithubDialog extends StatefulWidget {
  const _GithubDialog();

  @override
  State<_GithubDialog> createState() => _GithubDialogState();
}

class _GithubDialogState extends State<_GithubDialog> {
  GithubUserCode? _code;
  Timer? _poll;
  bool _started = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) return;
    _started = true;
    final api = AppScope.of(context).api;
    api.githubSignInStart().then(
      (code) {
        if (!mounted) return;
        setState(() => _code = code);
        _poll = Timer.periodic(const Duration(seconds: 5), (_) async {
          try {
            final login = await api.githubSignInPoll();
            if (login != null && mounted) Navigator.pop(context, true);
          } catch (e) {
            _poll?.cancel();
            if (!mounted) return;
            Navigator.pop(context, false);
            showError(context, e);
          }
        });
      },
      onError: (Object e) {
        if (!mounted) return;
        Navigator.pop(context, false);
        showError(context, e);
      },
    );
  }

  @override
  void dispose() {
    _poll?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final c = context.kern;
    final code = _code;
    return AlertDialog(
      title: const Text('Sign in with GitHub'),
      content: code == null
          ? const SizedBox(height: 80, child: Center(child: CircularProgressIndicator()))
          : Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text('Enter this code on github.com to let KernTeX pull and push your repositories:', style: TextStyle(color: c.textMuted)),
                const SizedBox(height: 14),
                Center(
                  child: SelectableText(
                    code.userCode,
                    style: const TextStyle(fontFamily: monoFont, fontSize: 28, fontWeight: FontWeight.w700, letterSpacing: 2),
                  ),
                ),
                const SizedBox(height: 14),
                FilledButton.icon(
                  icon: const Icon(Icons.open_in_new, size: 18),
                  label: const Text('Copy the code and open GitHub'),
                  onPressed: () async {
                    await Clipboard.setData(ClipboardData(text: code.userCode));
                    await launchUrl(Uri.parse(code.verificationUri), mode: LaunchMode.externalApplication);
                  },
                ),
                const SizedBox(height: 12),
                Row(
                  children: [
                    const SizedBox.square(dimension: 14, child: CircularProgressIndicator(strokeWidth: 2)),
                    const SizedBox(width: 10),
                    Expanded(
                      child: Text('Waiting for your confirmation …', style: TextStyle(color: c.textMuted, fontSize: 13)),
                    ),
                  ],
                ),
              ],
            ),
      actions: [
        TextButton(
          onPressed: () {
            AppScope.of(context).api.githubSignInCancel();
            Navigator.pop(context, false);
          },
          child: const Text('Cancel'),
        ),
      ],
    );
  }
}

class _TokenDialog extends StatefulWidget {
  const _TokenDialog();

  @override
  State<_TokenDialog> createState() => _TokenDialogState();
}

class _TokenDialogState extends State<_TokenDialog> {
  final _host = TextEditingController();
  final _user = TextEditingController();
  final _token = TextEditingController();
  bool _saving = false;

  bool get _complete => [_host, _user, _token].every((c) => c.text.trim().isNotEmpty);

  Future<void> _save() async {
    setState(() => _saving = true);
    final login = await guarded(
      context,
      () => AppScope.of(context).api.gitSaveLogin(_host.text.trim(), _user.text.trim(), _token.text.trim()),
    );
    if (!mounted) return;
    setState(() => _saving = false);
    if (login != null) Navigator.pop(context, true);
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Add a sign-in'),
    content: SingleChildScrollView(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          TextField(
            controller: _host,
            autofocus: true,
            autocorrect: false,
            keyboardType: TextInputType.url,
            decoration: const InputDecoration(labelText: 'Server', hintText: 'gitlab.com'),
            onChanged: (_) => setState(() {}),
          ),
          const SizedBox(height: 10),
          TextField(
            controller: _user,
            autocorrect: false,
            decoration: const InputDecoration(labelText: 'User name'),
            onChanged: (_) => setState(() {}),
          ),
          const SizedBox(height: 10),
          TextField(
            controller: _token,
            autocorrect: false,
            enableSuggestions: false,
            obscureText: true,
            decoration: const InputDecoration(
              labelText: 'Access token',
              helperText: 'Create one in the server’s settings (“Access tokens”), with permission to read and write repositories.',
              helperMaxLines: 3,
            ),
            onChanged: (_) => setState(() {}),
          ),
        ],
      ),
    ),
    actions: [
      TextButton(onPressed: () => Navigator.pop(context), child: const Text('Cancel')),
      FilledButton(onPressed: _complete && !_saving ? _save : null, child: const Text('Save')),
    ],
  );
}
