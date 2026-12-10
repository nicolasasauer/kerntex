// Fitting text into a URL (pure, tested in `scripts/url-text.test.mjs`).

/**
 * `text`, cut so that `encodeURIComponent(text)` stays within `maxEncoded`
 * characters. Spaces, slashes and line breaks triple in length when encoded,
 * non-ASCII letters grow even more, so a cut by characters isn't enough.
 */
export function fitEncoded(text: string, maxEncoded: number, note = "\n… (cut)"): string {
  if (encodeURIComponent(text).length <= maxEncoded) return text;
  const budget = maxEncoded - encodeURIComponent(note).length;
  let lo = 0;
  let hi = text.length;
  while (lo < hi) {
    const mid = Math.ceil((lo + hi) / 2);
    if (encodeURIComponent(safeSlice(text, mid)).length <= budget) lo = mid;
    else hi = mid - 1;
  }
  return safeSlice(text, lo) + note;
}

/** First `n` UTF-16 units, without splitting a surrogate pair (emoji). */
function safeSlice(text: string, n: number): string {
  const code = text.charCodeAt(n - 1);
  return code >= 0xd800 && code <= 0xdbff ? text.slice(0, n - 1) : text.slice(0, n);
}
