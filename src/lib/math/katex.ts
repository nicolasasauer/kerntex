// KaTeX is loaded the first time a formula is drawn, not at start-up.

type RenderModule = typeof import("./render");

let loading: Promise<RenderModule> | null = null;
let loaded: RenderModule | null = null;

export function loadMath(): Promise<RenderModule> {
  loading ??= import("./render").then((m) => (loaded = m));
  return loading;
}

/** The renderer if it is loaded already (so a component can draw without waiting a tick). */
export function mathNow(): RenderModule | null {
  return loaded;
}
