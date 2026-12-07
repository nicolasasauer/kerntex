import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app.dart';
import '../backend/models.dart';
import '../theme.dart';
import '../widgets/common.dart';

const _repository = 'https://github.com/nicolasasauer/kerntex';

class SettingsScreen extends StatefulWidget {
  const SettingsScreen({super.key});

  @override
  State<SettingsScreen> createState() => _SettingsScreenState();
}

class _SettingsScreenState extends State<SettingsScreen> {
  EngineStatus? _engines;
  bool _asked = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_asked) return;
    _asked = true;
    guarded(context, AppScope.of(context).api.detectEngines).then((e) {
      if (mounted) setState(() => _engines = e);
    });
  }

  @override
  Widget build(BuildContext context) {
    final scope = AppScope.of(context);
    final s = scope.settings;
    final c = context.kern;
    Widget heading(String text) => Padding(
      padding: const EdgeInsets.fromLTRB(16, 20, 16, 6),
      child: Text(
        text,
        style: TextStyle(color: c.textMuted, fontWeight: FontWeight.w600, fontSize: 13),
      ),
    );
    return Scaffold(
      appBar: AppBar(title: const Text('Settings')),
      body: ListenableBuilder(
        listenable: s,
        builder: (context, _) => ListView(
          children: [
            heading('Appearance'),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: SegmentedButton<ThemeMode>(
                segments: const [
                  ButtonSegment(value: ThemeMode.system, label: Text('System')),
                  ButtonSegment(value: ThemeMode.light, label: Text('Light')),
                  ButtonSegment(value: ThemeMode.dark, label: Text('Dark')),
                ],
                selected: {s.themeMode},
                onSelectionChanged: (v) => s.themeMode = v.first,
              ),
            ),
            heading('Editor'),
            ListTile(
              title: const Text('Font size'),
              subtitle: Slider(
                value: s.fontSize.toDouble(),
                min: 11,
                max: 24,
                divisions: 13,
                label: '${s.fontSize} px',
                onChanged: (v) => s.fontSize = v.round(),
              ),
              trailing: Text('${s.fontSize} px'),
            ),
            SwitchListTile(title: const Text('Wrap long lines'), value: s.wrap, onChanged: (v) => s.wrap = v),
            SwitchListTile(
              title: const Text('Check spelling'),
              subtitle: const Text('English and German, in .tex files. The language comes from the document.'),
              value: s.spellcheck,
              onChanged: (v) => s.spellcheck = v,
            ),
            heading('Compiling'),
            SwitchListTile(
              title: const Text('Compile while typing'),
              subtitle: const Text(
                'After a pause in typing, as long as the document builds in under 5 seconds. The compile button always works.',
              ),
              value: s.autoCompile,
              onChanged: (v) => s.autoCompile = v,
            ),
            heading('About'),
            ListTile(title: const Text('KernTeX'), subtitle: Text('Version ${scope.platform.version}')),
            ListTile(
              title: const Text('Engines'),
              subtitle: Text(
                _engines == null
                    ? 'Looking …'
                    : [
                        _engines!.tectonicVersion ?? (_engines!.tectonic == null ? 'No LaTeX engine in this build' : 'Tectonic'),
                        'Typst ${_engines!.typstVersion}',
                      ].join(' · '),
              ),
            ),
            ListTile(
              title: const Text('Source code and bug reports'),
              subtitle: const Text(_repository),
              trailing: const Icon(Icons.open_in_new, size: 18),
              onTap: () => launchUrl(Uri.parse(_repository), mode: LaunchMode.externalApplication),
            ),
            ListTile(
              title: const Text('Privacy'),
              subtitle: const Text('KernTeX collects no data. Everything stays on this device.'),
              trailing: const Icon(Icons.open_in_new, size: 18),
              onTap: () => launchUrl(Uri.parse('$_repository/blob/main/PRIVACY.md'), mode: LaunchMode.externalApplication),
            ),
          ],
        ),
      ),
    );
  }
}
