<script lang="ts">
  import FileWarning from "@lucide/svelte/icons/file-warning";
  import { loadPdfjs } from "../lib/pdfjs";
  import type { AppError } from "../lib/types";

  /**
   * One side of an image or PDF diff: the file as of the last commit, or on disk.
   * `bytes`: the file (null while loading); `error`: why it couldn't be read.
   */
  let { label, ext, bytes, error = null, tone }: { label: string; ext: string; bytes: ArrayBuffer | null; error?: AppError | null; tone: "old" | "new" } = $props();

  const MIME: Record<string, string> = {
    png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", svg: "image/svg+xml", webp: "image/webp", bmp: "image/bmp",
  };

  let url: string | null = $state(null);
  let canvas: HTMLCanvasElement | undefined = $state();
  let dims: string | null = $state(null);
  let pages = $state(0);
  let failed: string | null = $state(null);

  $effect(() => {
    const b = bytes;
    if (!b) return;
    failed = null;
    dims = null;
    if (ext !== "pdf") {
      const u = (url = URL.createObjectURL(new Blob([b], { type: MIME[ext] ?? "application/octet-stream" })));
      return () => URL.revokeObjectURL(u);
    }
    let stop = false;
    (async () => {
      try {
        const lib = await loadPdfjs();
        // pdf.js takes the buffer over: give it a copy, the other side may still need ours.
        const doc = await lib.getDocument({ data: new Uint8Array(b.slice(0)) }).promise;
        pages = doc.numPages;
        const page = await doc.getPage(1);
        const base = page.getViewport({ scale: 1 });
        dims = `${Math.round((base.width / 72) * 25.4)} × ${Math.round((base.height / 72) * 25.4)} mm`;
        const vp = page.getViewport({ scale: Math.min(3, 520 / base.width) * (window.devicePixelRatio || 1) });
        if (stop || !canvas) return;
        canvas.width = Math.floor(vp.width);
        canvas.height = Math.floor(vp.height);
        canvas.style.aspectRatio = `${vp.width} / ${vp.height}`;
        await page.render({ canvas, canvasContext: canvas.getContext("2d")!, viewport: vp }).promise;
        void doc.loadingTask.destroy();
      } catch (e) {
        failed = e instanceof Error ? e.message : String(e);
      }
    })();
    return () => {
      stop = true;
    };
  });

  function onLoad(e: Event) {
    const img = e.currentTarget as HTMLImageElement;
    if (img.naturalWidth) dims = `${img.naturalWidth} × ${img.naturalHeight} px`;
  }

  function fmtSize(n: number) {
    return n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(0)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`;
  }
</script>

<figure class="side {tone}">
  <figcaption>
    <span class="label">{label}</span>
    {#if bytes}<span class="muted">{[fmtSize(bytes.byteLength), dims, pages > 1 ? `page 1 of ${pages}` : null].filter(Boolean).join(" · ")}</span>{/if}
  </figcaption>
  <div class="stage">
    {#if error || failed}
      <div class="msg"><FileWarning size={26} strokeWidth={1.4} /><p>Couldn't show this version</p><p class="muted">{error?.title ?? failed}</p></div>
    {:else if !bytes}
      <span class="spinner"></span>
    {:else if ext === "pdf"}
      <canvas bind:this={canvas} class="page"></canvas>
    {:else if url}
      <img src={url} alt={label} onload={onLoad} />
    {/if}
  </div>
</figure>

<style>
  .side {
    margin: 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
    font-family: var(--font-ui);
  }
  figcaption {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    flex-wrap: wrap;
    padding: var(--space-1_5) var(--space-3);
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    font-size: var(--text-sm);
  }
  .label {
    font-weight: var(--weight-semibold);
  }
  .old .label {
    color: var(--danger);
  }
  .new .label {
    color: var(--success);
  }
  .stage {
    flex: 1;
    min-height: 160px;
    display: grid;
    place-items: center;
    padding: var(--space-4);
    /* Checkerboard so transparent areas are visible. */
    background-color: var(--surface-2);
    background-image: linear-gradient(45deg, var(--hover) 25%, transparent 25%), linear-gradient(-45deg, var(--hover) 25%, transparent 25%),
      linear-gradient(45deg, transparent 75%, var(--hover) 75%), linear-gradient(-45deg, transparent 75%, var(--hover) 75%);
    background-size: 20px 20px;
    background-position: 0 0, 0 10px, 10px -10px, -10px 0;
  }
  img,
  .page {
    max-width: 100%;
    max-height: calc(70vh - 120px);
    object-fit: contain;
    box-shadow: var(--shadow-lg);
  }
  .page {
    background: #fff;
  }
  .msg {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    color: var(--text-muted);
  }
  .msg p {
    margin: var(--space-1) 0 0;
  }
</style>
