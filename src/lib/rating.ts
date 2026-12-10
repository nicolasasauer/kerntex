// Once KernTeX has proven useful, ask (once) for a rating in the Microsoft Store.
// Only for Store installs, only after successful builds on several different days,
// and never again after the user answered or dismissed it twice.
import { api, isTauri } from "./api";
import { toast } from "./toasts.svelte";
import { markAsked, recordBuild, shouldAsk, type RatingState } from "./ratingRules";

const KEY = "kerntex.rating";

type State = RatingState;

function load(): State {
  try {
    return { builds: 0, days: [], asked: 0, done: false, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return { builds: 0, days: [], asked: 0, done: false };
  }
}

const save = (s: State) => localStorage.setItem(KEY, JSON.stringify(s));

let storeInstall: Promise<boolean> | null = null;

/** Called after every successful build. */
export async function noteGoodBuild() {
  if (!isTauri) return;
  if (load().done) return;
  const s = recordBuild(load(), new Date().toISOString().slice(0, 10));
  save(s);
  if (!shouldAsk(s)) return;
  storeInstall ??= api.isStoreInstall().catch(() => false);
  if (!(await storeInstall)) return;
  save(markAsked(s));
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
