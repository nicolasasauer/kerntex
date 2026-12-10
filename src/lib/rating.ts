// Once KernTeX has proven useful, ask (once) for a rating in the Microsoft Store.
// Only for Store installs, only after successful builds on several different days,
// and never again after the user answered or dismissed it twice.
import { api, isTauri } from "./api";
import { toast } from "./toasts.svelte";

const KEY = "kerntex.rating";
const BUILDS = 5;
const DAYS = 3;

interface State {
  builds: number;
  days: string[];
  asked: number;
  done: boolean;
}

function load(): State {
  try {
    return { builds: 0, days: [], asked: 0, done: false, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return { builds: 0, days: [], asked: 0, done: false };
  }
}

const save = (s: State) => localStorage.setItem(KEY, JSON.stringify(s));

/** Whether to ask now, given the state (pure, for tests). */
export function shouldAsk(s: State): boolean {
  return !s.done && s.asked < 2 && s.builds >= BUILDS * (s.asked + 1) && s.days.length >= DAYS;
}

let storeInstall: Promise<boolean> | null = null;

/** Called after every successful build. */
export async function noteGoodBuild() {
  if (!isTauri) return;
  const s = load();
  if (s.done) return;
  const today = new Date().toISOString().slice(0, 10);
  s.builds++;
  if (!s.days.includes(today)) s.days = [...s.days, today].slice(-DAYS);
  save(s);
  if (!shouldAsk(s)) return;
  storeInstall ??= api.isStoreInstall().catch(() => false);
  if (!(await storeInstall)) return;
  s.asked++;
  save(s);
  toast(
    {
      kind: "info",
      source: "KernTeX",
      title: "Enjoying KernTeX?",
      body: "A rating in the Microsoft Store helps others find it. It takes a few seconds.",
      action: {
        label: "Rate KernTeX",
        run: () => {
          save({ ...load(), done: true });
          void api.openStoreReview().catch(() => {});
        },
      },
    },
    20000,
  );
}
