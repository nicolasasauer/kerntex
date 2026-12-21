<script lang="ts">
  import DiffPreview from "./DiffPreview.svelte";
  import { toAppError } from "../lib/api";
  import type { AppError } from "../lib/types";

  /**
   * An image or PDF shown before and after a change, side by side. `before`
   * and `after` read one version each; null where that version doesn't exist
   * (a new file has no before, a deleted one no after).
   */
  let { ext, before, after, beforeLabel, afterLabel }: {
    ext: string;
    before: (() => Promise<ArrayBuffer>) | null;
    after: (() => Promise<ArrayBuffer>) | null;
    beforeLabel: string;
    afterLabel: string;
  } = $props();

  type Side = { bytes: ArrayBuffer | null; error: AppError | null };
  let old = $state<Side>({ bytes: null, error: null });
  let now = $state<Side>({ bytes: null, error: null });
  /** Same bytes on both sides: only the name or the file mode changed. */
  const same = $derived(!!old.bytes && !!now.bytes && equal(old.bytes, now.bytes));

  function equal(a: ArrayBuffer, b: ArrayBuffer) {
    if (a.byteLength !== b.byteLength) return false;
    const x = new Uint8Array(a);
    const y = new Uint8Array(b);
    for (let i = 0; i < x.length; i++) if (x[i] !== y[i]) return false;
    return true;
  }

  function load(read: () => Promise<ArrayBuffer>, set: (s: Side) => void) {
    set({ bytes: null, error: null });
    read().then(
      (bytes) => set({ bytes, error: null }),
      (e) => set({ bytes: null, error: toAppError(e) }),
    );
  }

  $effect(() => {
    if (before) load(before, (s) => (old = s));
  });
  $effect(() => {
    if (after) load(after, (s) => (now = s));
  });
</script>

{#if same}<p class="msg muted">The content is unchanged (only the name or the file mode changed).</p>{/if}
<div class="pictures" class:two={!!before && !!after}>
  {#if before}<DiffPreview label={beforeLabel} {ext} tone="old" {...old} />{/if}
  {#if after}<DiffPreview label={afterLabel} {ext} tone="new" {...now} />{/if}
</div>

<style>
  .pictures {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-4) var(--space-5);
  }
  .pictures.two {
    grid-template-columns: 1fr 1fr;
  }
  .msg {
    margin: 0;
    padding: var(--space-4) var(--space-5) 0;
    font-family: var(--font-ui);
  }
</style>
