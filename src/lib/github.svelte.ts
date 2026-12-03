// “Sign in with GitHub” (Android): the app shows a code, the user confirms it
// on github.com in the browser (src-tauri/src/core/github.rs). The user leaves
// the app for that, so the waiting lives here and not in a dialog: it goes on
// when the dialog closes, picks up again when the app returns to the screen,
// and continues after Android ended the app in the background.

import { api, toAppError } from "./api";
import { toast } from "./toasts.svelte";
import type { AppError, GithubUserCode, GitLogin } from "./types";

class GithubSignIn {
  /** The code that waits for its confirmation. */
  code: GithubUserCode | null = $state(null);
  starting = $state(false);
  /** GitHub couldn't be reached at the last try; trying again. */
  offline = $state(false);
  /** Why the last attempt ended without a sign-in. */
  error: AppError | null = $state(null);
  /** The last finished sign-in; lists of sign-ins reload when it changes. */
  login: GitLogin | null = $state(null);

  #timer: ReturnType<typeof setInterval> | undefined;
  #checking = false;
  #onReturn = () => {
    if (document.visibilityState === "visible") void this.check();
  };

  async start() {
    if (this.starting) return;
    this.starting = true;
    this.error = null;
    try {
      this.code = await api.githubSignInStart();
      this.offline = false;
      this.#watch();
    } catch (e) {
      this.error = toAppError(e);
    } finally {
      this.starting = false;
    }
  }

  /** At app start: a code from before the app was closed may still be valid. */
  async resume() {
    try {
      const code = await api.githubSignInPending();
      if (!code || this.code) return;
      this.code = code;
      this.#watch();
      void this.check();
    } catch {
      // Not on this platform.
    }
  }

  async cancel() {
    this.#stop();
    this.code = null;
    this.error = null;
    await api.githubSignInCancel().catch(() => {});
  }

  /** Asks once whether the code was confirmed. The backend keeps GitHub's pace. */
  async check() {
    const mine = this.code;
    if (!mine || this.#checking) return;
    this.#checking = true;
    try {
      const r = await api.githubSignInPoll();
      if (this.code !== mine) return;
      this.offline = r.offline;
      if (r.login) {
        this.#stop();
        this.code = null;
        this.login = r.login;
        toast({ kind: "success", source: "Git", title: `Signed in to ${r.login.host}`, body: `as ${r.login.username}` });
      }
    } catch (e) {
      if (this.code !== mine) return;
      this.#stop();
      this.code = null;
      this.error = toAppError(e);
    } finally {
      this.#checking = false;
    }
  }

  #watch() {
    this.#stop();
    this.#timer = setInterval(() => void this.check(), 2000);
    document.addEventListener("visibilitychange", this.#onReturn);
    window.addEventListener("focus", this.#onReturn);
  }

  #stop() {
    clearInterval(this.#timer);
    document.removeEventListener("visibilitychange", this.#onReturn);
    window.removeEventListener("focus", this.#onReturn);
    this.offline = false;
  }
}

export const github = new GithubSignIn();
