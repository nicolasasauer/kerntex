import 'package:flutter/material.dart';

import 'backend/api.dart';
import 'backend/models.dart';
import 'screens/start_screen.dart';
import 'state/settings.dart';
import 'state/workspace.dart';
import 'theme.dart';
import 'widgets/git_prompts.dart';

/// What every screen can reach: the core, the settings and the two parts
/// that are platform views (replaced by plain widgets in tests).
class AppScope extends InheritedWidget {
  const AppScope({
    super.key,
    required this.api,
    required this.settings,
    required this.platform,
    required this.editorBuilder,
    required this.pdfBuilder,
    required super.child,
  });

  final Api api;
  final Settings settings;
  final PlatformInfo platform;

  /// The text editor of a workspace.
  final Widget Function(Workspace workspace) editorBuilder;

  /// A PDF view of the file at `path`.
  final Widget Function(Workspace? workspace, String path) pdfBuilder;

  static AppScope of(BuildContext context) => context.dependOnInheritedWidgetOfExactType<AppScope>()!;

  @override
  bool updateShouldNotify(AppScope old) => api != old.api || settings != old.settings;
}

final _navigator = GlobalKey<NavigatorState>();

class KernApp extends StatelessWidget {
  const KernApp({
    super.key,
    required this.api,
    required this.settings,
    required this.platform,
    required this.editorBuilder,
    required this.pdfBuilder,
  });

  final Api api;
  final Settings settings;
  final PlatformInfo platform;
  final Widget Function(Workspace workspace) editorBuilder;
  final Widget Function(Workspace? workspace, String path) pdfBuilder;

  @override
  Widget build(BuildContext context) => AppScope(
    api: api,
    settings: settings,
    platform: platform,
    editorBuilder: editorBuilder,
    pdfBuilder: pdfBuilder,
    child: ListenableBuilder(
      listenable: settings,
      builder: (context, _) => MaterialApp(
        title: 'KernTeX',
        debugShowCheckedModeBanner: false,
        theme: kernTheme(Brightness.light),
        darkTheme: kernTheme(Brightness.dark),
        themeMode: settings.themeMode,
        themeAnimationDuration: kernDuration,
        // Git's sign-in questions can come up on any screen (clone, pull, push).
        navigatorKey: _navigator,
        builder: (context, child) => GitPromptListener(api: api, navigator: _navigator, child: child!),
        home: const StartScreen(),
      ),
    ),
  );
}
