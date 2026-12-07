import 'dart:async';

import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

import '../backend/api.dart';
import '../backend/models.dart';
import '../theme.dart';

/// Shows Git's sign-in questions (`git://askpass`) as a dialog, wherever the
/// user is, and sends the answer back. Closing the dialog cancels the
/// operation that asked.
class GitPromptListener extends StatefulWidget {
  const GitPromptListener({super.key, required this.api, required this.navigator, required this.child});

  final Api api;

  /// The app's navigator: the dialog covers whatever screen is open.
  final GlobalKey<NavigatorState> navigator;
  final Widget child;

  @override
  State<GitPromptListener> createState() => _GitPromptListenerState();
}

class _GitPromptListenerState extends State<GitPromptListener> {
  StreamSubscription<Object?>? _sub;
  GlobalKey<NavigatorState> get _navigator => widget.navigator;

  /// The prompt on screen, so a timeout can close it.
  int? _open;

  @override
  void initState() {
    super.initState();
    _sub = widget.api.events.listen((event) {
      if (event.name == 'git://askpass') {
        _ask(GitPrompt.fromJson(asMap(event.payload)));
      } else if (event.name == 'git://askpass-closed' && event.payload == _open) {
        _navigator.currentState?.pop();
      }
    });
  }

  @override
  void dispose() {
    _sub?.cancel();
    super.dispose();
  }

  Future<void> _ask(GitPrompt prompt) async {
    final navigator = _navigator.currentState;
    if (navigator == null) return;
    _open = prompt.id;
    final answer = await showDialog<(String, bool)>(
      context: navigator.context,
      barrierDismissible: false,
      builder: (context) => _PromptDialog(prompt),
    );
    _open = null;
    try {
      await widget.api.gitAskpassRespond(prompt.id, answer?.$1, remember: answer?.$2 ?? false);
    } catch (_) {
      // The prompt is gone (timed out): nothing to answer.
    }
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

class _PromptDialog extends StatefulWidget {
  const _PromptDialog(this.prompt);
  final GitPrompt prompt;

  @override
  State<_PromptDialog> createState() => _PromptDialogState();
}

class _PromptDialogState extends State<_PromptDialog> {
  final _text = TextEditingController();
  late bool _remember = widget.prompt.rememberLabel != null;

  void _submit() {
    if (_text.text.isNotEmpty) Navigator.pop(context, (_text.text, _remember));
  }

  @override
  Widget build(BuildContext context) {
    final p = widget.prompt;
    final c = context.kern;
    final secret = p.kind == 'password';
    final host = p.host ?? 'the remote';
    return AlertDialog(
      title: Text('Sign in to $host'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(switch (p.kind) {
            'username' => 'Git asks for your user name.',
            'password' =>
              p.username == null ? 'Git asks for your password or access token.' : 'Password or access token for ${p.username}.',
            _ => p.text,
          }, style: TextStyle(color: c.textMuted)),
          const SizedBox(height: 12),
          TextField(
            controller: _text,
            autofocus: true,
            autocorrect: false,
            enableSuggestions: false,
            obscureText: secret,
            decoration: InputDecoration(labelText: secret ? 'Password or token' : 'User name'),
            onSubmitted: (_) => _submit(),
          ),
          if (p.helpHint != null)
            Padding(
              padding: const EdgeInsets.only(top: 10),
              child: Text(p.helpHint!, style: TextStyle(color: c.textMuted, fontSize: 13)),
            ),
          if (p.helpUrl != null)
            TextButton.icon(
              icon: const Icon(Icons.open_in_new, size: 16),
              label: Text(p.helpLabel ?? 'Create a token'),
              onPressed: () => launchUrl(Uri.parse(p.helpUrl!), mode: LaunchMode.externalApplication),
            ),
          if (p.rememberLabel != null && secret)
            CheckboxListTile(
              value: _remember,
              contentPadding: EdgeInsets.zero,
              controlAffinity: ListTileControlAffinity.leading,
              title: Text('Remember (${p.rememberLabel})'),
              onChanged: (v) => setState(() => _remember = v ?? false),
            ),
        ],
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(context), child: const Text('Cancel')),
        FilledButton(onPressed: _submit, child: const Text('Sign in')),
      ],
    );
  }
}
