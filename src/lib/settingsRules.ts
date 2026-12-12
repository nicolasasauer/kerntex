// Reading stored settings safely (pure, tested in `scripts/settings.test.mjs`).

export const FONT_MIN = 9;
export const FONT_MAX = 28;

/** Allowed values of the settings that are a choice. */
const CHOICES: Record<string, readonly unknown[]> = {
  theme: ["system", "light", "dark"],
  engine: ["tectonic", "latexmk"],
  flavor: ["pdflatex", "xelatex", "lualatex"],
  autoCompile: ["always", "fast", "off"],
  completionAccept: ["tab", "enter", "both"],
  formulaMode: ["inline", "display", "numbered", "lines"],
};

/** Numbers outside these bounds are brought back in. */
const RANGES: Record<string, [number, number]> = {
  autosaveDelayMs: [300, 60_000],
  fontSize: [FONT_MIN, FONT_MAX],
};

const isPlainObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/**
 * `defaults` with the stored values that fit: a value of another type than
 * the default's (`recent: null`, `autosaveDelayMs: "abc"`), a choice this
 * version doesn't know (an engine a newer or older version wrote), or a
 * number out of range falls back to the default (numbers are clamped), so
 * one bad value can't break the app or autosave on every keystroke.
 */
export function mergeStored<T extends Record<string, unknown>>(defaults: T, stored: unknown): T {
  const out: Record<string, unknown> = structuredClone(defaults);
  if (!isPlainObject(stored)) return out as T;
  for (const [key, def] of Object.entries(defaults)) {
    const v = stored[key];
    if (v === undefined) continue;
    if (CHOICES[key]) {
      if (CHOICES[key].includes(v)) out[key] = v;
    } else if (key === "pdfZoom") {
      if (v === "fit-width" || v === "fit-page" || (typeof v === "number" && Number.isFinite(v) && v > 0.05 && v <= 10)) out[key] = v;
    } else if (typeof def === "number") {
      if (typeof v === "number" && Number.isFinite(v)) {
        const r = RANGES[key];
        out[key] = r ? Math.min(r[1], Math.max(r[0], v)) : v;
      }
    } else if (Array.isArray(def)) {
      if (Array.isArray(v)) out[key] = key === "recent" ? v.filter((r) => isPlainObject(r) && typeof r.root === "string") : v.filter((x) => typeof x === "string");
    } else if (isPlainObject(def)) {
      if (isPlainObject(v)) out[key] = mergeStored(def, v);
    } else if (typeof v === typeof def) {
      out[key] = v;
    }
  }
  return out as T;
}
