import 'backend.dart';
import 'models.dart';

/// Typed access to the core's commands (the names of `src/lib/api.ts`).
class Api {
  Api(this.backend);

  final Backend backend;

  Stream<BackendEvent> get events => backend.events;

  Future<Map<String, Object?>> _map(String command, [Map<String, Object?> args = const {}]) async =>
      asMap(await backend.call(command, args));

  Future<List<T>> _list<T>(String command, Map<String, Object?> args, T Function(Map<String, Object?>) item) async => [
    for (final e in await backend.call(command, args) as List) item(asMap(e)),
  ];

  // --- Projects ---
  Future<PlatformInfo> platformInfo() async => PlatformInfo.fromJson(await _map('platform_info'));
  Future<EngineStatus> detectEngines() async => EngineStatus.fromJson(await _map('detect_engines'));
  Future<List<ProjectEntry>> listProjects() => _list('list_projects', const {}, ProjectEntry.fromJson);
  Future<void> deleteProject(String root) => backend.call('delete_project', {'root': root});
  Future<String> newProject(String name, Template template) async =>
      await backend.call('new_project', {'name': name, 'template': template.id}) as String;
  Future<String> welcomeProject({bool typst = false}) async =>
      await backend.call(typst ? 'typst_welcome_project' : 'welcome_project', {'fresh': false}) as String;
  Future<String> importZip(String zip) async => await backend.call('import_zip', {'zip': zip}) as String;
  Future<ProjectInfo> openProject(String root) async => ProjectInfo.fromJson(await _map('open_project', {'root': root}));

  // --- Files ---
  Future<List<FileNode>> readTree(String root) => _list('read_tree', {'root': root}, FileNode.fromJson);
  Future<String> readFile(String root, String path) async => await backend.call('read_file', {'root': root, 'path': path}) as String;

  /// [expected]: content tag of the text that was loaded; the save is refused
  /// (code "changedOnDisk" / "deletedOnDisk") if the file changed since.
  Future<void> writeFile(String root, String path, String content, String? expected) =>
      backend.call('write_file', {'root': root, 'path': path, 'content': content, 'expected': expected});
  Future<void> createFile(String root, String path) => backend.call('create_file', {'root': root, 'path': path});
  Future<void> createDir(String root, String path) => backend.call('create_dir', {'root': root, 'path': path});
  Future<void> renamePath(String root, String from, String to) => backend.call('rename_path', {'root': root, 'from': from, 'to': to});
  Future<void> trashPath(String root, String path) => backend.call('trash_path', {'root': root, 'path': path});
  Future<List<String>> importFiles(String root, String dir, List<String> sources) async => [
    for (final p in await backend.call('import_files', {'root': root, 'dir': dir, 'sources': sources}) as List) p as String,
  ];
  Future<void> saveProjectSettings(String root, Map<String, Object?> settings) =>
      backend.call('save_project_settings', {'root': root, 'settings': settings});
  Future<Object?> scanRefs(String root) => backend.call('scan_refs', {'root': root});
  Future<void> watchProject(String root) => backend.call('watch_project', {'root': root});
  Future<void> unwatchProject() => backend.call('unwatch_project');

  // --- Compiling ---
  Future<CompileResult> compile({required String root, required String mainFile, required String engine, required String flavor}) async =>
      CompileResult.fromJson(
        await _map('compile', {
          'request': {'root': root, 'mainFile': mainFile, 'engine': engine, 'flavor': flavor},
        }),
      );
  Future<void> cancelCompile() => backend.call('cancel_compile');

  /// The compiled PDF, or null before the first successful build.
  Future<String?> pdfPath(String root, String mainFile) async =>
      await backend.call('pdf_path', {'root': root, 'mainFile': mainFile}) as String?;

  /// kind: "pdf", "zip" or "clean-zip"; returns the exported file's path.
  Future<String> exportForShare(String root, String? mainFile, String kind) async =>
      await backend.call('export_for_share', {'root': root, 'mainFile': mainFile, 'kind': kind}) as String;
  Future<PdfSpot?> synctexForward(String root, String mainFile, String file, int line) async {
    final r = await backend.call('synctex_forward', {'root': root, 'mainFile': mainFile, 'file': file, 'line': line});
    return r == null ? null : PdfSpot.fromJson(asMap(r));
  }

  Future<SourceSpot?> synctexBackward(String root, String mainFile, int page, double x, double y) async {
    final r = await backend.call('synctex_backward', {'root': root, 'mainFile': mainFile, 'page': page, 'x': x, 'y': y});
    return r == null ? null : SourceSpot.fromJson(asMap(r));
  }

  // --- Spell checking (the editor draws the result) ---
  Future<Object?> spellCheck(String root, String path, String text, String? mainFile, String? fallback) =>
      backend.call('spell_check', {'root': root, 'path': path, 'text': text, 'mainFile': mainFile, 'fallback': fallback});
  Future<List<String>> spellSuggest(String language, String word) async => [
    for (final s in await backend.call('spell_suggest', {'language': language, 'word': word}) as List) s as String,
  ];
  Future<void> spellAddWord(String root, String word) => backend.call('spell_add_word', {'root': root, 'word': word});

  // --- Git ---
  Future<GitStatus> gitStatus(String root) async => GitStatus.fromJson(await _map('git_status', {'root': root}));
  Future<String> gitDiff(String root, String path, String? oldPath) async =>
      await backend.call('git_diff', {'root': root, 'path': path, 'oldPath': oldPath}) as String;
  Future<String> gitSuggestMessage(String root) async => await backend.call('git_suggest_message', {'root': root}) as String;
  Future<void> gitInit(String root) => backend.call('git_init', {'root': root});
  Future<CommitInfo> gitCommit(String root, String message) async =>
      CommitInfo.fromJson(await _map('git_commit', {'root': root, 'message': message}));
  Future<PullResult> gitPull(String root) async => PullResult.fromJson(await _map('git_pull', {'root': root}));
  Future<void> gitPush(String root) => backend.call('git_push', {'root': root});

  /// [quiet]: the background check, which never asks for a sign-in.
  Future<GitStatus> gitFetch(String root, {required bool quiet}) async =>
      GitStatus.fromJson(await _map('git_fetch', {'root': root, 'quiet': quiet}));
  Future<String> gitClone(String url) async => await backend.call('git_clone', {'url': url}) as String;
  Future<void> gitCancel() => backend.call('git_cancel');
  Future<void> gitSetRemote(String root, String url) => backend.call('git_set_remote', {'root': root, 'url': url});
  Future<void> gitSetIdentity(String root, String name, String email) =>
      backend.call('git_set_identity', {'root': root, 'name': name, 'email': email});
  Future<void> gitAbortMerge(String root) => backend.call('git_abort_merge', {'root': root});

  /// Settles a conflicted file as [resolution] says and stages it.
  Future<void> gitResolveConflict(String root, String path, Resolution resolution) =>
      backend.call('git_resolve_conflict', {'root': root, 'path': path, 'resolution': resolution.json});

  /// [value] null = canceled.
  Future<void> gitAskpassRespond(int id, String? value, {bool remember = false}) => backend.call('git_askpass_respond', {
    'id': id,
    'answer': value == null ? null : {'value': value, 'remember': remember},
  });
  Future<List<GitLogin>> gitLogins() => _list('git_logins', const {}, GitLogin.fromJson);
  Future<GitLogin> gitSaveLogin(String host, String username, String token) async =>
      GitLogin.fromJson(await _map('git_save_login', {'host': host, 'username': username, 'token': token}));
  Future<void> gitRemoveLogin(String host) => backend.call('git_remove_login', {'host': host});
  Future<GithubUserCode> githubSignInStart() async => GithubUserCode.fromJson(await _map('github_sign_in_start'));

  /// The saved sign-in once the code was confirmed; null while waiting.
  Future<GitLogin?> githubSignInPoll() async {
    final login = (await _map('github_sign_in_poll'))['login'];
    return login == null ? null : GitLogin.fromJson(asMap(login));
  }

  Future<void> githubSignInCancel() => backend.call('github_sign_in_cancel');
}
