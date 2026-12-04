// node --test scripts/
// SyncTeX ↔ viewer coordinates for turned pages (src/lib/pdfRotate.ts),
// checked against pdf.js itself on a PDF with one page per `/Rotate` value.
import { test } from "node:test";
import assert from "node:assert/strict";
import { getDocument } from "pdfjs-dist/legacy/build/pdf.mjs";
import { fromViewPoint, normalizeRotation, toViewPoint, toViewRect } from "../src/lib/pdfRotate.ts";

const W = 200;
const H = 300;

/** A minimal PDF: four empty W × H pages with /Rotate 0, 90, 180, 270. */
function rotatedPdf() {
  const objs = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R 6 0 R] /Count 4 >>",
    ...[0, 90, 180, 270].map((r) => `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${W} ${H}] /Rotate ${r} >>`),
  ];
  let out = "%PDF-1.4\n";
  const offsets = [];
  objs.forEach((o, i) => {
    offsets.push(out.length);
    out += `${i + 1} 0 obj\n${o}\nendobj\n`;
  });
  const xref = out.length;
  out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n`;
  for (const o of offsets) out += `${String(o).padStart(10, "0")} 00000 n \n`;
  out += `trailer\n<< /Size ${objs.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return new TextEncoder().encode(out);
}

const close = (a, b) => assert.ok(Math.abs(a - b) < 1e-9, `${a} ≠ ${b}`);

test("normalizes /Rotate values", () => {
  assert.equal(normalizeRotation(0), 0);
  assert.equal(normalizeRotation(-90), 270);
  assert.equal(normalizeRotation(450), 90);
  assert.equal(normalizeRotation(180), 180);
});

test("matches pdf.js for 0, 90, 180 and 270 degrees", async () => {
  const doc = await getDocument({ data: rotatedPdf() }).promise;
  for (let i = 1; i <= 4; i++) {
    const page = await doc.getPage(i);
    const vp = page.getViewport({ scale: 1 });
    for (const [x, y] of [
      [0, 0],
      [20, 30],
      [150, 260],
      [W, H],
    ]) {
      // pdf.js takes PDF user space: y from the bottom.
      const [eu, ev] = vp.convertToViewportPoint(x, H - y);
      const [u, v] = toViewPoint(x, y, page.rotate, W, H);
      close(u, eu);
      close(v, ev);
      const [bx, by] = fromViewPoint(u, v, page.rotate, W, H);
      close(bx, x);
      close(by, y);
    }
    // A rectangle stays inside the turned page and keeps its area.
    const r = toViewRect({ x: 20, y: 30, width: 100, height: 10 }, page.rotate, W, H);
    assert.ok(r.x >= 0 && r.y >= 0 && r.x + r.width <= vp.width + 1e-9 && r.y + r.height <= vp.height + 1e-9, JSON.stringify(r));
    close(r.width * r.height, 1000);
    if (page.rotate % 180 === 90) assert.deepEqual([r.width, r.height], [10, 100]);
  }
  await doc.loadingTask.destroy();
});
