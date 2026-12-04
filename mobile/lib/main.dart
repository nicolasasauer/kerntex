import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

import 'app.dart';
import 'backend/api.dart';
import 'backend/backend.dart';
import 'backend/native_backend.dart';
import 'state/settings.dart';
import 'theme.dart';
import 'widgets/editor_view.dart';
import 'widgets/pdf_view.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  try {
    // The same places as the Tauri app (src-tauri/src/lib.rs): projects and
    // private data in the app's data folder, the rest in its cache.
    final data = (await getApplicationSupportDirectory()).path;
    final cache = (await getApplicationCacheDirectory()).path;
    final api = Api(NativeBackend.start(projects: p.join(data, 'projects'), data: data, cache: cache));
    final platform = await api.platformInfo();
    final settings = await Settings.load();
    runApp(
      KernApp(
        api: api,
        settings: settings,
        platform: platform,
        editorBuilder: (workspace) => EditorView(workspace: workspace),
        pdfBuilder: (workspace, path) => PdfPane(workspace: workspace, path: path),
      ),
    );
  } catch (e) {
    runApp(_StartFailed(e is AppError ? e : AppError.internal(e)));
  }
}

/// The core didn't start: say so, with the details, instead of a blank screen.
class _StartFailed extends StatelessWidget {
  const _StartFailed(this.error);
  final AppError error;

  @override
  Widget build(BuildContext context) => MaterialApp(
    theme: kernTheme(Brightness.light),
    darkTheme: kernTheme(Brightness.dark),
    home: Scaffold(
      body: SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text('KernTeX couldn’t start', style: TextStyle(fontSize: 20, fontWeight: FontWeight.w600)),
              const SizedBox(height: 12),
              Text('${error.sourceLabel}: ${error.title}'),
              if (error.detail != null) Padding(padding: const EdgeInsets.only(top: 8), child: SelectableText(error.detail!)),
              const SizedBox(height: 12),
              Text(error.hint ?? 'Reinstall the app. If it keeps happening, report it on GitHub with the details above.'),
            ],
          ),
        ),
      ),
    ),
  );
}
