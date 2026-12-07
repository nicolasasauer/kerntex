/// The core's data, as in `src/lib/types.ts` (which mirrors the serde types
/// in `src-tauri/src/core`). Only what the shell shows is read.
library;

List<T> _list<T>(Object? json, T Function(Map<String, Object?>) item) => [
  for (final e in (json as List? ?? const [])) item((e as Map).cast<String, Object?>()),
];

Map<String, Object?> asMap(Object? json) => (json as Map).cast<String, Object?>();

class PlatformInfo {
  PlatformInfo.fromJson(Map<String, Object?> j)
    : projectsDir = j['projectsDir'] as String,
      managesGitLogins = j['managesGitLogins'] as bool? ?? false,
      githubSignIn = j['githubSignIn'] as bool? ?? false,
      version = j['version'] as String? ?? '';

  final String projectsDir;

  /// Git sign-ins are kept by KernTeX (no system credential manager).
  final bool managesGitLogins;
  final bool githubSignIn;
  final String version;
}

class ProjectEntry {
  ProjectEntry.fromJson(Map<String, Object?> j)
    : root = j['root'] as String,
      name = j['name'] as String,
      kind = j['kind'] as String,
      modified = DateTime.fromMillisecondsSinceEpoch((j['modified'] as num).toInt() * 1000),
      git = j['git'] as bool? ?? false;

  final String root;
  final String name;

  /// "latex", "typst" or "other".
  final String kind;
  final DateTime modified;
  final bool git;
}

class FileNode {
  FileNode.fromJson(Map<String, Object?> j)
    : name = j['name'] as String,
      path = j['path'] as String,
      isDir = j['isDir'] as bool,
      generated = j['generated'] as bool? ?? false,
      children = _list(j['children'], FileNode.fromJson);

  final String name;

  /// Relative to the project root, with `/`.
  final String path;
  final bool isDir;

  /// Build output (aux files): shown dimmed.
  final bool generated;
  final List<FileNode> children;
}

class ProjectInfo {
  ProjectInfo.fromJson(Map<String, Object?> j)
    : root = j['root'] as String,
      name = j['name'] as String,
      tree = _list(j['tree'], FileNode.fromJson),
      mainFile = j['mainFile'] as String?,
      settings = asMap(j['settings']),
      hintFlavor = (j['hints'] as Map?)?['flavor'] as String?;

  final String root;
  final String name;
  final List<FileNode> tree;
  final String? mainFile;

  /// `.kerntex/project.json` as it is, so saving keeps what the shell doesn't know.
  final Map<String, Object?> settings;
  final String? hintFlavor;
}

class Diagnostic {
  Diagnostic.fromJson(Map<String, Object?> j)
    : severity = j['severity'] as String,
      source = j['source'] as String,
      file = j['file'] as String?,
      line = (j['line'] as num?)?.toInt(),
      column = (j['column'] as num?)?.toInt(),
      endColumn = (j['endColumn'] as num?)?.toInt(),
      message = j['message'] as String,
      hint = j['hint'] as String?,
      json = j;

  /// "error", "warning" or "info".
  final String severity;
  final String source;
  final String? file;
  final int? line;
  final int? column;
  final int? endColumn;
  final String message;
  final String? hint;

  /// As received, for the editor (which reads the same shape).
  final Map<String, Object?> json;
}

class CompileResult {
  CompileResult.fromJson(Map<String, Object?> j)
    : ok = j['ok'] as bool,
      canceled = j['canceled'] as bool? ?? false,
      pdfPath = j['pdfPath'] as String?,
      diagnostics = _list(j['diagnostics'], Diagnostic.fromJson),
      durationMs = (j['durationMs'] as num).toInt(),
      log = j['log'] as String? ?? '',
      engineLabel = j['engineLabel'] as String? ?? '';

  final bool ok;
  final bool canceled;
  final String? pdfPath;
  final List<Diagnostic> diagnostics;
  final int durationMs;
  final String log;
  final String engineLabel;

  int get errors => diagnostics.where((d) => d.severity == 'error').length;
  int get warnings => diagnostics.where((d) => d.severity == 'warning').length;
}

class Progress {
  Progress.fromJson(Map<String, Object?> j)
    : stage = j['stage'] as String,
      detail = j['detail'] as String?,
      elapsedMs = (j['elapsedMs'] as num?)?.toInt() ?? 0;

  final String stage;
  final String? detail;
  final int elapsedMs;
}

class EngineStatus {
  EngineStatus.fromJson(Map<String, Object?> j)
    : tectonic = j['tectonic'] as String?,
      tectonicVersion = j['tectonicVersion'] as String?,
      tectonicCacheReady = j['tectonicCacheReady'] as bool? ?? false,
      typstVersion = j['typstVersion'] as String? ?? '';

  /// Path of the bundled Tectonic; null if this build has none.
  final String? tectonic;
  final String? tectonicVersion;

  /// False until Tectonic has downloaded its package bundle once.
  final bool tectonicCacheReady;
  final String typstVersion;
}

class GitChange {
  GitChange.fromJson(Map<String, Object?> j) : path = j['path'] as String, oldPath = j['oldPath'] as String?, kind = j['kind'] as String;

  final String path;
  final String? oldPath;

  /// "modified", "added", "deleted", "renamed", "untracked" or "conflicted".
  final String kind;
}

class CommitInfo {
  CommitInfo.fromJson(Map<String, Object?> j)
    : hash = j['hash'] as String,
      subject = j['subject'] as String,
      time = DateTime.fromMillisecondsSinceEpoch((j['time'] as num).toInt() * 1000);

  final String hash;
  final String subject;
  final DateTime time;
}

class GitStatus {
  GitStatus.fromJson(Map<String, Object?> j)
    : gitVersion = j['gitVersion'] as String?,
      repo = j['repo'] as bool? ?? false,
      branch = j['branch'] as String?,
      upstream = j['upstream'] as String?,
      ahead = (j['ahead'] as num?)?.toInt() ?? 0,
      behind = (j['behind'] as num?)?.toInt() ?? 0,
      remoteUrl = j['remoteUrl'] as String?,
      hasCommits = j['hasCommits'] as bool? ?? false,
      lastCommit = j['lastCommit'] == null ? null : CommitInfo.fromJson(asMap(j['lastCommit'])),
      merging = j['merging'] as bool? ?? false,
      identityName = (j['identity'] as Map?)?['name'] as String?,
      identityEmail = (j['identity'] as Map?)?['email'] as String?,
      changes = _list(j['changes'], GitChange.fromJson);

  /// Null: Git isn't available in this build.
  final String? gitVersion;
  final bool repo;
  final String? branch;
  final String? upstream;
  final int ahead;
  final int behind;
  final String? remoteUrl;
  final bool hasCommits;
  final CommitInfo? lastCommit;
  final bool merging;
  final String? identityName;
  final String? identityEmail;
  final List<GitChange> changes;

  bool get hasIdentity => (identityName ?? '').isNotEmpty && (identityEmail ?? '').isNotEmpty;
  List<GitChange> get conflicts => changes.where((c) => c.kind == 'conflicted').toList();
}

class PullResult {
  PullResult.fromJson(Map<String, Object?> j)
    : updated = j['updated'] as bool? ?? false,
      conflicts = [for (final c in (j['conflicts'] as List? ?? const [])) c as String];

  final bool updated;
  final List<String> conflicts;
}

/// Git asks for a sign-in (`git://askpass`).
class GitPrompt {
  GitPrompt.fromJson(Map<String, Object?> j)
    : id = (j['id'] as num).toInt(),
      kind = j['kind'] as String,
      text = j['text'] as String,
      host = j['host'] as String?,
      username = j['username'] as String?,
      helpUrl = (j['help'] as Map?)?['url'] as String?,
      helpLabel = (j['help'] as Map?)?['label'] as String?,
      helpHint = (j['help'] as Map?)?['hint'] as String?,
      rememberLabel = (j['remember'] as Map?)?['label'] as String?;

  final int id;

  /// "username", "password" or "other".
  final String kind;

  /// Git's own text, e.g. "Username for 'https://github.com':".
  final String text;
  final String? host;
  final String? username;

  /// Where a token is created on well-known hosts.
  final String? helpUrl;
  final String? helpLabel;
  final String? helpHint;

  /// Where the sign-in can be remembered; null = nowhere safe.
  final String? rememberLabel;
}

class GitLogin {
  GitLogin.fromJson(Map<String, Object?> j) : host = j['host'] as String, username = j['username'] as String;

  final String host;
  final String username;
}

/// “Sign in with GitHub”: the code to confirm on github.com.
class GithubUserCode {
  GithubUserCode.fromJson(Map<String, Object?> j) : userCode = j['userCode'] as String, verificationUri = j['verificationUri'] as String;

  final String userCode;
  final String verificationUri;
}

/// A rectangle on a PDF page in big points from its top-left corner.
class PdfRect {
  PdfRect.fromJson(Map<String, Object?> j)
    : x = (j['x'] as num).toDouble(),
      y = (j['y'] as num).toDouble(),
      width = (j['width'] as num).toDouble(),
      height = (j['height'] as num).toDouble();

  final double x, y, width, height;
}

/// Source → PDF: the page (1-based) and the text lines a source line became.
class PdfSpot {
  PdfSpot.fromJson(Map<String, Object?> j) : page = (j['page'] as num).toInt(), boxes = _list(j['boxes'], PdfRect.fromJson);

  final int page;
  final List<PdfRect> boxes;
}

/// PDF → source: project-relative file and 1-based line.
class SourceSpot {
  SourceSpot.fromJson(Map<String, Object?> j) : file = j['file'] as String, line = (j['line'] as num).toInt();

  final String file;
  final int line;
}

/// New-project templates (`core/templates.rs`).
enum Template {
  article('article', 'Article', 'LaTeX'),
  report('report', 'Report', 'LaTeX'),
  beamer('beamer', 'Slides (Beamer)', 'LaTeX'),
  letter('letter', 'Letter', 'LaTeX'),
  blank('blank', 'Blank', 'LaTeX'),
  typstArticle('typstArticle', 'Article', 'Typst'),
  typstReport('typstReport', 'Report', 'Typst'),
  typstSlides('typstSlides', 'Slides', 'Typst'),
  typstLetter('typstLetter', 'Letter', 'Typst'),
  typstBlank('typstBlank', 'Blank', 'Typst');

  const Template(this.id, this.label, this.language);
  final String id;
  final String label;
  final String language;
}

/// How a conflicted file is settled (`Resolution` in src/lib/types.ts).
class Resolution {
  const Resolution._(this.json);

  /// The file with every conflicting spot settled, written as given.
  Resolution.text(String content) : json = {'kind': 'text', 'content': content};

  /// The whole file as the local branch has it (also for binary files).
  static const mine = Resolution._({'kind': 'mine'});

  /// The whole file as the branch pulled in has it.
  static const theirs = Resolution._({'kind': 'theirs'});

  /// The file as it is on disk now.
  static const asIs = Resolution._({'kind': 'asIs'});

  static const delete = Resolution._({'kind': 'delete'});

  final Map<String, Object?> json;
}
