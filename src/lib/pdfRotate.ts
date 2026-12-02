/**
 * SyncTeX works in the page as TeX made it; the PDF viewer shows a page
 * turned by its `/Rotate` entry (landscape pages, `\pdfpageattr{/Rotate 90}`).
 * These convert between the two. Coordinates are big points from the
 * top-left corner, y downwards; `w` and `h` are the unrotated page's size.
 */

export type Rect = { x: number; y: number; width: number; height: number };

/** A `/Rotate` value as 0, 90, 180 or 270 (clockwise). */
export function normalizeRotation(deg: number): 0 | 90 | 180 | 270 {
  const r = (((Math.round(deg / 90) * 90) % 360) + 360) % 360;
  return r as 0 | 90 | 180 | 270;
}

/** A point on the unrotated page → where the viewer shows it. */
export function toViewPoint(x: number, y: number, rotate: number, w: number, h: number): [number, number] {
  switch (normalizeRotation(rotate)) {
    case 90:
      return [h - y, x];
    case 180:
      return [w - x, h - y];
    case 270:
      return [y, w - x];
    default:
      return [x, y];
  }
}

/** A point the viewer shows → the same point on the unrotated page. */
export function fromViewPoint(u: number, v: number, rotate: number, w: number, h: number): [number, number] {
  switch (normalizeRotation(rotate)) {
    case 90:
      return [v, h - u];
    case 180:
      return [w - u, h - v];
    case 270:
      return [w - v, u];
    default:
      return [u, v];
  }
}

/** A rectangle on the unrotated page → where the viewer shows it. */
export function toViewRect(r: Rect, rotate: number, w: number, h: number): Rect {
  const [ax, ay] = toViewPoint(r.x, r.y, rotate, w, h);
  const [bx, by] = toViewPoint(r.x + r.width, r.y + r.height, rotate, w, h);
  return { x: Math.min(ax, bx), y: Math.min(ay, by), width: Math.abs(bx - ax), height: Math.abs(by - ay) };
}
