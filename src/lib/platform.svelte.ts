// Where KernTeX runs: desktop or Android (touch UI, projects inside the app),
// and how much room the window has.

import { api, isTauri } from "./api";

export const platform = $state({
  /** Android: projects live in the app, files come and go through the system. */
  mobile: false,
  projectsDir: "",
  managesGitLogins: false,
  /** “Sign in with GitHub” is offered in the Git sign-ins. */
  githubSignIn: false,
  ready: false,
});

/** Window size, updated on resize and rotation. */
export const viewport = $state({
  width: typeof window !== "undefined" ? window.innerWidth : 1200,
  height: typeof window !== "undefined" ? window.innerHeight : 800,
  /** The on-screen keyboard is open (the window shrank a lot without rotating). */
  keyboard: false,
});

/** Phone-sized window: one panel at a time with tabs at the bottom. */
export function isCompact(): boolean {
  return platform.mobile && viewport.width < 760;
}

/** Touch screen (mobile app or coarse pointer): larger targets, no hover-only controls. */
export function isTouch(): boolean {
  return platform.mobile || (typeof window !== "undefined" && window.matchMedia("(pointer: coarse)").matches);
}

let tallest = { w: 0, h: 0 };

function measure() {
  const w = window.innerWidth;
  const h = window.innerHeight;
  // The tallest height seen at this width is the height without keyboard.
  if (w !== tallest.w) tallest = { w, h };
  else tallest.h = Math.max(tallest.h, h);
  viewport.width = w;
  viewport.height = h;
  viewport.keyboard = platform.mobile && h < tallest.h * 0.75;
}

export async function initPlatform() {
  if (typeof window === "undefined") return;
  measure();
  window.addEventListener("resize", measure);
  // In the browser mock, `?mobile` shows the Android UI (for development and screenshots).
  const forceMobile = !isTauri && new URLSearchParams(location.search).has("mobile");
  try {
    const info = await api.platformInfo();
    platform.mobile = info.mobile || forceMobile;
    platform.projectsDir = info.projectsDir;
    platform.managesGitLogins = info.managesGitLogins || forceMobile;
    platform.githubSignIn = info.githubSignIn || forceMobile;
  } catch {
    platform.mobile = forceMobile;
  }
  document.documentElement.classList.toggle("mobile", platform.mobile);
  platform.ready = true;
  measure();
}
