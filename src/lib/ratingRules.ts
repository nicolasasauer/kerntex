// When to ask for a Store rating (pure, so `scripts/rating.test.mjs` can test it).

export const BUILDS = 5;
export const DAYS = 3;

export interface RatingState {
  builds: number;
  /** Distinct days with a good build since the last time we asked (at most `DAYS`). */
  days: string[];
  asked: number;
  done: boolean;
}

export function shouldAsk(s: RatingState): boolean {
  return !s.done && s.asked < 2 && s.builds >= BUILDS * (s.asked + 1) && s.days.length >= DAYS;
}

/** A good build on `today` (YYYY-MM-DD). */
export function recordBuild(s: RatingState, today: string): RatingState {
  const days = s.days.includes(today) ? s.days : [...s.days, today].slice(-DAYS);
  return { ...s, builds: s.builds + 1, days };
}

/** The prompt was shown: a second one needs `DAYS` new days of use, not just more builds the same day. */
export function markAsked(s: RatingState): RatingState {
  return { ...s, asked: s.asked + 1, days: [] };
}
