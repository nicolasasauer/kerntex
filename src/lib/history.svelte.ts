// Git history shown in the Git panel: the commits of the project folder, or
// of one file (followed across renames), with the files each commit changed.
// The Git work happens in the backend (`git::log`, `git::commit_files`,
// `git::commit_diff` in src-tauri/src/core/git.rs).

import { api, toAppError } from "./api";
import { ws } from "./workspace.svelte";
import { git } from "./git.svelte";
import type { AppError, CommitFile, LogEntry } from "./types";

/** A file of a commit whose diff is shown. */
export interface CommitDiffTarget {
  commit: LogEntry;
  file: CommitFile;
}

class HistoryState {
  commits: LogEntry[] = $state([]);
  more = $state(false);
  loading = $state(false);
  error: AppError | null = $state(null);
  /** Only the commits that changed this file (project-relative), or all. */
  file: string | null = $state(null);
  /** Expanded commit and its files (null while loading). */
  open: string | null = $state(null);
  files: Record<string, CommitFile[] | AppError> = $state({});
  diffFor: CommitDiffTarget | null = $state(null);

  /** What the list was loaded for; a change (new commit, pull, other project) reloads it. */
  #key: string | null = null;
  #root: string | null = null;
  #seq = 0;

  /** Called when the panel shows the history: loads it unless it's current. */
  sync() {
    const st = git.status;
    const root = ws.project?.root ?? null;
    if (!root || !st?.repo) {
      this.#key = null;
      this.commits = [];
      this.more = false;
      this.error = null;
      return;
    }
    if (this.#root !== root) {
      // Another project: nothing of the previous one applies.
      if (this.#root !== null) this.file = null;
      this.#root = root;
      this.open = null;
      this.files = {};
    }
    const key = [st.branch, st.lastCommit?.hash ?? "", st.upstream, st.ahead, this.file ?? ""].join("\0");
    if (key === this.#key) return;
    this.#key = key;
    void this.load(false);
  }

  /** Shows the history of one file (null: of the whole project). */
  showFile(path: string | null) {
    if (this.file === path) return;
    this.file = path;
    this.open = null;
    this.sync();
  }

  async load(more: boolean) {
    const root = ws.project?.root;
    if (!root) return;
    const seq = ++this.#seq;
    this.loading = true;
    try {
      const page = await api.gitLog(root, this.file, more ? this.commits.length : 0);
      if (seq !== this.#seq) return;
      this.commits = more ? [...this.commits, ...page.commits] : page.commits;
      this.more = page.more;
      this.error = null;
    } catch (e) {
      if (seq === this.#seq) this.error = toAppError(e);
    } finally {
      if (seq === this.#seq) this.loading = false;
    }
  }

  /** Expands a commit (or collapses it again) and loads its files once. */
  async toggle(c: LogEntry) {
    if (this.open === c.hash) {
      this.open = null;
      return;
    }
    this.open = c.hash;
    const root = ws.project?.root;
    if (!root || Array.isArray(this.files[c.hash])) return;
    try {
      this.files[c.hash] = await api.gitCommitFiles(root, c.hash);
    } catch (e) {
      this.files[c.hash] = toAppError(e);
    }
  }
}

export const history = new HistoryState();
