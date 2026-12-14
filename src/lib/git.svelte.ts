// Git panel state: status of the open project's repository and the actions
// behind the panel's buttons. All Git work happens in the backend
// (src-tauri/src/core/git.rs), which calls the system `git`.

import { api, confirmDialog, toAppError } from "./api";
import { ws } from "./workspace.svelte";
import { settings } from "./settings.svelte";
import { dismiss, toast, toastError } from "./toasts.svelte";
import { platform } from "./platform.svelte";
import { needGitSignIn } from "./commands.svelte";
import type { AppError, GitChange, GitPrompt, GitStatus, Resolution } from "./types";

/** Least time between two background checks of the remote. */
export const CHECK_EVERY_MS = 2 * 60_000;

export interface GitOp {
  label: string;
  /** Latest progress line from Git ("Writing objects: 45% (9/20)"). */
  line: string | null;
  startedAt: number;
  /** Network operations can be stopped. */
  cancelable: boolean;
  /** Which way data flows, for the animated Git tab icon. */
  direction?: "push" | "pull";
}

class GitState {
  status: GitStatus | null = $state(null);
  /** Status couldn't be read (shown in the panel). */
  error: AppError | null = $state(null);
  loading = $state(false);
  message = $state("");
  /** The user typed in the message field: don't replace it with a suggestion. */
  edited = $state(false);
  suggesting = $state(false);
  op: GitOp | null = $state(null);
  /** File whose diff is shown. */
  diffFor: GitChange | null = $state(null);
  /** Git asks for a sign-in (shown as a dialog). */
  prompt: GitPrompt | null = $state(null);
  /** The last check of the remote (see `checkRemote`): when, and why it failed. */
  remoteCheck: { at: number; error: AppError | null } | null = $state(null);
  checking = $state(false);
  /** Conflicted file shown in the merge dialog. */
  resolving: string | null = $state(null);

  #root: string | null = null;
  #fetching: Promise<void> | null = null;
  /** `behind` the user was last told about, so a toast comes once per new commit. */
  #announced = 0;
  /** The "new commits" toast, gone once a pull starts. */
  #announceToast: number | null = null;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #unlisten: (() => void) | null = null;
  #unlistenPrompt: (() => void) | null = null;
  #unlistenPromptClosed: (() => void) | null = null;

  get changeCount() {
    return this.status?.repo ? this.status.changes.length : 0;
  }

  get conflicts() {
    return this.status?.changes.filter((c) => c.kind === "conflicted") ?? [];
  }

  /** Something can be committed right now. */
  get canCommit() {
    const s = this.status;
    return !!s?.repo && !!s.identity && !this.op && (s.changes.length > 0 || s.merging) && this.conflicts.length === 0;
  }

  /** Local commits that aren't on the remote yet (or the branch was never pushed). */
  get unpushed() {
    const s = this.status;
    return !!s?.repo && !!s.remote && s.hasCommits && !!s.branch && (!s.upstream || s.ahead > 0);
  }

  /** Nothing to commit, but commits to push: the primary button pushes instead. */
  get canPush() {
    const s = this.status;
    return this.unpushed && !this.op && !s?.merging && s?.changes.length === 0;
  }

  async init() {
    this.#unlisten ??= await api.onGitProgress((p) => {
      if (this.op) this.op = { ...this.op, line: p.line };
    });
    this.#unlistenPrompt ??= await api.onGitAskpass((p) => {
      this.prompt = p;
      if (this.op) this.op = { ...this.op, line: `Waiting for you to sign in to ${p.host ?? "the remote"}…` };
    });
    this.#unlistenPromptClosed ??= await api.onGitAskpassClosed((id) => {
      if (this.prompt?.id === id) this.prompt = null;
    });
  }

  /** The user's answer to the sign-in dialog; null = canceled. */
  async answerPrompt(answer: { value: string; remember: boolean } | null) {
    const p = this.prompt;
    if (!p) return;
    this.prompt = null;
    if (this.op) this.op = { ...this.op, line: answer ? "Signing in…" : "Canceling…" };
    await api.gitAskpassRespond(p.id, answer);
  }

  /** Errors of a pull/push; a failed sign-in offers to try again. */
  #networkError(e: unknown, retry: () => void) {
    const err = toAppError(e);
    // Android keeps the sign-ins itself: open them, then repeat the step.
    if (err.code === "gitSignIn" && platform.managesGitLogins) {
      const host = this.status?.remoteUrl?.match(/^https?:\/\/(?:[^@/]+@)?([^/:]+)/i)?.[1].toLowerCase() ?? null;
      return needGitSignIn(host, retry);
    }
    toastError(err, err.code === "gitSignIn" ? { label: "Sign in again", run: retry } : undefined);
  }

  /** Re-reads the status soon (coalesces bursts of saves). */
  schedule(ms = 400) {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => this.refresh(), ms);
  }

  async refresh() {
    const root = ws.project?.root ?? null;
    if (root !== this.#root) {
      // Another project: forget everything about the previous one.
      this.#root = root;
      this.status = null;
      this.error = null;
      this.message = "";
      this.edited = false;
      this.remoteCheck = null;
      this.resolving = null;
      this.#announced = 0;
    }
    if (!root) return;
    this.loading = true;
    try {
      const st = await api.gitStatus(root);
      if (ws.project?.root !== root) return;
      this.status = st;
      this.error = null;
      if (st.behind < this.#announced) this.#announced = st.behind;
      if (this.resolving && !this.conflicts.some((c) => c.path === this.resolving)) this.resolving = null;
      if (!this.edited) this.suggest();
      // A project just opened: ask the remote what's new right away.
      if (!this.remoteCheck) void this.checkRemote({ force: true });
    } catch (e) {
      this.error = toAppError(e);
    } finally {
      this.loading = false;
    }
  }

  /**
   * Asks the remote what's new (`git fetch`, no file changes) and tells the
   * user when there are commits to pull. Runs when a project opens, when the
   * window comes back to the front and every few minutes; `force` skips the
   * wait between checks. Never asks for a sign-in: without one it says so in
   * the Git panel (see `signInToRemote`).
   */
  async checkRemote({ force = false } = {}) {
    const root = this.#root;
    const st = this.status;
    if (!root || !st?.repo || !st.upstream || !settings.autoFetch || this.op || this.#fetching) return;
    if (!force && this.remoteCheck && Date.now() - this.remoteCheck.at < CHECK_EVERY_MS) return;
    // A sign-in that failed stays failed until the user does something about it.
    if (!force && this.remoteCheck?.error?.code === "gitSignIn") return;
    this.checking = true;
    this.#fetching = (async () => {
      try {
        const next = await api.gitFetch(root, true);
        if (this.#root !== root) return;
        this.status = next;
        this.remoteCheck = { at: Date.now(), error: null };
        this.#announce();
      } catch (e) {
        if (this.#root === root) this.remoteCheck = { at: Date.now(), error: toAppError(e) };
      }
    })();
    try {
      await this.#fetching;
    } finally {
      this.#fetching = null;
      this.checking = false;
    }
  }

  /** The background check couldn't sign in: check once more, this time asking for the sign-in. */
  async signInToRemote() {
    const root = this.#root;
    if (!root || this.op) return;
    await this.#fetching;
    try {
      const next = await this.#run(`Checking ${this.status?.upstream ?? this.remoteName}…`, true, () => api.gitFetch(root, false), "pull");
      this.status = next;
      this.remoteCheck = { at: Date.now(), error: null };
      this.#announce();
      if (next.behind === 0) toast({ kind: "success", source: "Git", title: "Signed in", body: "You're up to date with the remote." }, 3000);
    } catch (e) {
      this.remoteCheck = { at: Date.now(), error: toAppError(e) };
      this.#networkError(e, () => this.signInToRemote());
    }
  }

  /** New commits on the remote since the user was last told: a toast that pulls. */
  #announce() {
    const st = this.status;
    const n = st?.behind ?? 0;
    if (!st || n <= this.#announced) {
      this.#announced = Math.min(this.#announced, n);
      return;
    }
    this.#announced = n;
    if (this.op) return;
    const local = st.changes.length;
    if (this.#announceToast !== null) dismiss(this.#announceToast);
    this.#announceToast = toast(
      {
        kind: "info",
        source: "Git",
        title: `${n} new commit${n === 1 ? "" : "s"} on ${st.upstream ?? this.remoteName}`,
        body: local
          ? `Pull to get ${n === 1 ? "it" : "them"}. Your ${local} uncommitted change${local === 1 ? " stays" : "s stay"}; if Git can't combine them, it says so first and nothing is lost.`
          : `Pull to get ${n === 1 ? "it" : "them"} into your files.`,
        action: { label: "Pull", run: () => this.pull() },
      },
      12000,
    );
  }

  /** Pre-fills the message from what changed (rule-based, see core/git.rs). */
  async suggest(force = false) {
    const root = this.#root;
    const st = this.status;
    if (!root || !st?.repo || (this.edited && !force)) return;
    if (st.changes.length === 0 && !st.merging) {
      if (!this.edited) this.message = "";
      return;
    }
    this.suggesting = true;
    try {
      const msg = await api.gitSuggestMessage(root);
      if (force || !this.edited) {
        this.message = msg;
        this.edited = false;
      }
    } catch {
      /* no suggestion; the field stays as it is */
    } finally {
      this.suggesting = false;
    }
  }

  /**
   * Throws away the uncommitted changes of these files (after asking): edited
   * and deleted files go back to the last commit, new files go to the trash
   * (their tabs close). Open tabs of the others show the restored text; Ctrl+Z
   * in the editor brings the edits back.
   */
  async discard(changes: GitChange[]) {
    const root = this.#root;
    const list = changes.filter((c) => c.kind !== "conflicted");
    if (!root || this.op || list.length === 0) return false;
    const fresh = list.filter((c) => c.kind === "untracked" || c.kind === "added");
    const what = list.length === 1 ? `the changes to “${list[0].path}”` : `the changes to ${list.length} files`;
    const parts = [`Discard ${what}?`, ""];
    if (fresh.length < list.length) parts.push(list.length === 1 ? "The file goes back to how it was in the last commit." : "Edited and deleted files go back to how they were in the last commit.");
    if (fresh.length) parts.push(fresh.length === 1 && list.length === 1 ? "It's a new file, so it moves to the trash." : `New files (${fresh.length}) move to the trash.`);
    // Only what is true for these files: a new file's tab closes, so Ctrl+Z can't help there.
    const edited = list.filter((c) => c.kind !== "deleted" && !fresh.includes(c));
    if (edited.length) {
      parts.push("", list.length === 1 ? "While the file is open, Ctrl+Z in the editor brings your text back." : "In an edited file that is open, Ctrl+Z in the editor brings your text back.");
    }
    if (!(await confirmDialog(parts.join("\n"), "Discard changes", { ok: "Discard", cancel: "Cancel" }))) return false;
    if (this.op) return false;
    // Unsaved edits are saved first, so the reloaded tab isn't a conflict and Ctrl+Z still has them.
    await ws.saveAll();
    let failed = false;
    // Commit, pull and push wait while files are put back.
    await this.#run("Discarding changes", false, async () => {
      for (const c of list) {
        try {
          await api.gitDiscard(root, c.path, c.oldPath);
        } catch (e) {
          failed = true;
          toastError(toAppError(e));
          continue;
        }
        if (!fresh.includes(c)) continue;
        // The file is in the trash now: its tab goes with it (a new folder: the tabs of its files).
        const gone = (p: string) => p === c.path || (c.path.endsWith("/") && p.startsWith(c.path));
        for (const t of ws.tabs.filter((t) => gone(t.path) && !t.dirty && !t.conflict)) await ws.closeTab(t.path);
      }
    });
    await this.#filesChanged();
    await this.refresh();
    if (!failed) toast({ kind: "success", source: "Git", title: list.length === 1 ? `Discarded the changes to “${list[0].path}”` : `Discarded the changes to ${list.length} files` });
    return !failed;
  }

  setMessage(text: string) {
    this.message = text;
    this.edited = text.trim().length > 0;
  }

  async #run<T>(label: string, cancelable: boolean, f: () => Promise<T>, direction?: "push" | "pull"): Promise<T> {
    // Two Git processes on the same refs get in each other's way: let a background check finish.
    await this.#fetching;
    this.op = { label, line: null, startedAt: performance.now(), cancelable, direction };
    try {
      return await f();
    } finally {
      this.op = null;
    }
  }

  /** Saves open files first, so the commit contains what the user sees. */
  async #saveFirst(): Promise<boolean> {
    if (ws.dirtyCount === 0) return true;
    this.op = { label: "Saving files…", line: null, startedAt: performance.now(), cancelable: false };
    const ok = await ws.saveAll();
    this.op = null;
    return ok;
  }

  get remoteName() {
    return this.status?.remote ?? "remote";
  }

  /** Commit, then (with `push`) pull and push: the usual "sync" in one click. */
  async commit(push: boolean) {
    const root = this.#root;
    if (!root || this.op) return;
    if (!(await this.#saveFirst())) return;
    await this.refresh();
    const st = this.status;
    if (!st?.repo) return;
    if (st.changes.length === 0 && !st.merging) {
      if (push && st.ahead > 0) return this.push();
      toast({ kind: "info", source: "Git", title: "Nothing to commit", body: "All changes are already committed." });
      return;
    }
    if (push && st.remote && !st.branch) {
      // Detached HEAD: the push would fail after the commit, leaving a commit on no branch.
      toast({
        kind: "warning",
        source: "Git",
        title: "No branch is checked out",
        body: "The repository is in “detached HEAD” state, so nothing can be pushed. Check out a branch in a terminal (git switch main), or use Commit only.",
      }, 10000);
      return;
    }
    if (!this.message.trim()) await this.suggest(true);
    const message = this.message.trim();
    if (!message) {
      toast({ kind: "warning", source: "Git", title: "The commit message is empty", body: "Describe in a few words what you changed." });
      return;
    }
    try {
      const c = await this.#run("Committing…", false, () => api.gitCommit(root, message));
      this.message = "";
      this.edited = false;
      await this.refresh();
      if (!push || !st.remote) {
        toast({ kind: "success", source: "Git", title: `Committed “${c.subject}”`, body: st.remote ? "Not pushed yet — use “Commit & Push” or Push to upload it." : null });
        return;
      }
      try {
        if (await this.#sync(root, st.upstream != null)) {
          toast({ kind: "success", source: "Git", title: `Committed and pushed “${c.subject}”`, body: `to ${st.remote}${st.branch ? `/${st.branch}` : ""}` });
        }
      } catch (e) {
        // Committed already: trying again only needs the push.
        this.#networkError(e, () => this.push());
      }
    } catch (e) {
      toastError(toAppError(e));
    } finally {
      await this.refresh();
    }
  }

  /** Pull (if the branch is already on the remote), then push. False if stopped. */
  async #sync(root: string, pullFirst: boolean): Promise<boolean> {
    if (pullFirst) {
      const r = await this.#run(`Getting changes from ${this.remoteName}…`, true, () => api.gitPull(root), "pull");
      this.#pulled();
      if (r.updated) await this.#filesChanged();
      if (r.conflicts.length) {
        this.#conflictToast(r.conflicts);
        return false;
      }
    }
    await this.#run(`Pushing to ${this.remoteName}…`, true, () => api.gitPush(root), "push");
    return true;
  }

  async push() {
    const root = this.#root;
    if (!root || this.op) return;
    try {
      if (await this.#sync(root, this.status?.upstream != null)) {
        toast({ kind: "success", source: "Git", title: `Pushed to ${this.remoteName}` });
      }
    } catch (e) {
      this.#networkError(e, () => this.push());
    } finally {
      await this.refresh();
    }
  }

  async pull() {
    const root = this.#root;
    if (!root || this.op) return;
    if (!(await this.#saveFirst())) return;
    try {
      const r = await this.#run(`Getting changes from ${this.remoteName}…`, true, () => api.gitPull(root), "pull");
      this.#pulled();
      if (r.updated) await this.#filesChanged();
      if (r.conflicts.length) this.#conflictToast(r.conflicts);
      else toast({ kind: "success", source: "Git", title: r.updated ? "Got the latest changes" : "Already up to date" }, 2500);
    } catch (e) {
      this.#networkError(e, () => this.pull());
    } finally {
      await this.refresh();
    }
  }

  /** A pull also fetched: the remote is freshly checked, and its toast is done. */
  #pulled() {
    this.remoteCheck = { at: Date.now(), error: null };
    if (this.#announceToast !== null) dismiss(this.#announceToast);
    this.#announceToast = null;
  }

  /** Files on disk changed (pull, discard, merge abort): show the new text in open tabs, recompile. */
  async #filesChanged() {
    await ws.reloadFromDisk();
    if (settings.compileOnSave) ws.compile();
  }

  /** A pull stopped on conflicts: go straight to choosing, file by file. */
  #conflictToast(files: string[]) {
    this.resolving = files[0];
  }

  /**
   * Settles a conflicted file as the user chose. Once the last one is
   * settled, offers to finish the merge.
   */
  async resolve(path: string, how: Resolution): Promise<boolean> {
    const root = this.#root;
    if (!root) return false;
    try {
      await api.gitResolveConflict(root, path, how);
    } catch (e) {
      toastError(toAppError(e));
      return false;
    }
    await ws.reloadFromDisk();
    await this.refresh();
    const next = this.conflicts[0];
    if (next) {
      this.resolving = next.path;
    } else {
      this.resolving = null;
      if (this.status?.merging) {
        const upstream = this.status.upstream ?? this.remoteName;
        toast(
          {
            kind: "success",
            source: "Git",
            title: "All conflicts resolved",
            body: `Finish the merge to combine your work with ${upstream}.`,
            action: { label: this.status.remote ? "Commit & Push" : "Commit", run: () => this.commit(!!this.status?.remote) },
          },
          15000,
        );
      }
    }
    return true;
  }

  async cancel() {
    // Also ends an open sign-in prompt (the backend cancels it).
    this.prompt = null;
    await api.gitCancel();
  }

  async setUp() {
    const root = this.#root;
    if (!root) return;
    try {
      await this.#run("Setting up Git…", false, () => api.gitInit(root));
      toast({ kind: "success", source: "Git", title: "Git is set up for this project", body: "Build output (.kerntex/out/) is ignored. Make your first commit below." });
      await ws.refreshTree();
    } catch (e) {
      toastError(toAppError(e));
    } finally {
      await this.refresh();
    }
  }

  /** Saves the remote URL; with `push`, uploads the existing commits right away. */
  async setRemote(url: string, push = false): Promise<boolean> {
    const root = this.#root;
    if (!root) return false;
    try {
      await api.gitSetRemote(root, url);
    } catch (e) {
      toastError(toAppError(e));
      await this.refresh();
      return false;
    }
    await this.refresh();
    if (push && this.unpushed) {
      await this.push();
    } else {
      toast({
        kind: "success",
        source: "Git",
        title: "Remote saved",
        body: this.unpushed ? "Your commits aren't on the remote yet — push to upload them." : url.trim(),
      });
    }
    return true;
  }

  async setIdentity(name: string, email: string): Promise<boolean> {
    const root = this.#root;
    if (!root) return false;
    try {
      await api.gitSetIdentity(root, name, email);
      return true;
    } catch (e) {
      toastError(toAppError(e));
      return false;
    } finally {
      await this.refresh();
    }
  }

  async abortMerge() {
    const root = this.#root;
    if (!root || this.op) return;
    try {
      await this.#run("Aborting the merge…", false, () => api.gitAbortMerge(root));
      await this.#filesChanged();
      toast({ kind: "info", source: "Git", title: "Merge aborted", body: "Your files are back to how they were before the pull." });
    } catch (e) {
      toastError(toAppError(e));
    } finally {
      await this.refresh();
    }
  }
}

export const git = new GitState();

/** "github.com/you/thesis" from an https or ssh remote URL. */
export function remoteLabel(url: string | null): string {
  if (!url) return "";
  const m = url.match(/^(?:[a-z+]+:\/\/)?(?:[^@/]+@)?([^/:]+)[:/](.+?)(?:\.git)?\/?$/i);
  return m ? `${m[1]}/${m[2]}` : url;
}

export function timeAgo(unixSecs: number): string {
  const s = Math.max(0, Date.now() / 1000 - unixSecs);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 86400 * 30) return `${Math.floor(s / 86400)} d ago`;
  return new Date(unixSecs * 1000).toLocaleDateString();
}
