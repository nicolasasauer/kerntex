/// The door to KernTeX's Rust core: commands in, answers and events out.
/// The commands are the Tauri app's (`src/lib/api.ts`, docs/flutter.md).
library;

/// An error from the core. It always says where it came from, what happened
/// and how to fix it (DESIGN.md, rule 3).
class AppError implements Exception {
  const AppError({required this.source, required this.title, this.detail, this.hint, this.code});

  factory AppError.fromJson(Object? json) {
    if (json is Map && json['title'] is String) {
      return AppError(
        source: json['source'] as String? ?? 'app',
        title: json['title'] as String,
        detail: json['detail'] as String?,
        hint: json['hint'] as String?,
        code: json['code'] as String?,
      );
    }
    return AppError.internal(json);
  }

  /// Something the shell itself didn't expect.
  factory AppError.internal(Object? error) => AppError(
    source: 'app',
    title: 'Something went wrong inside KernTeX',
    detail: '$error',
    hint: 'Please try again. If it keeps happening, report it on GitHub with the details above.',
  );

  /// "fileSystem", "engine", "archive", "git", "zotero" or "app".
  final String source;
  final String title;
  final String? detail;
  final String? hint;

  /// Set for errors the UI handles specially: "changedOnDisk",
  /// "deletedOnDisk", "synctexMissing", "gitSignIn".
  final String? code;

  /// The source as shown to the user.
  String get sourceLabel => switch (source) {
    'fileSystem' => 'File system',
    'engine' => 'TeX engine',
    'archive' => 'ZIP',
    'git' => 'Git',
    'zotero' => 'Zotero',
    _ => 'KernTeX',
  };

  @override
  String toString() => '[$source] $title${detail == null ? '' : ': $detail'}';
}

/// Something the core reports on its own: `compile://progress`,
/// `git://progress`, `git://askpass`, `git://askpass-closed`, `fs://changed`.
class BackendEvent {
  const BackendEvent(this.name, this.payload);
  final String name;
  final Object? payload;
}

abstract class Backend {
  /// Runs [command]; completes with its JSON result or fails with an [AppError].
  Future<Object?> call(String command, [Map<String, Object?> args = const {}]);

  Stream<BackendEvent> get events;
}
