<script lang="ts">
  import type { DiffLine } from "../lib/diff";

  let { lines }: { lines: DiffLine[] } = $props();
</script>

<table>
  <tbody>
    {#each lines as l, i (i)}
      {#if l.kind === "hunk"}
        <tr class="hunk"><td class="ln"></td><td class="ln"></td><td class="code">{l.text || "⋯"}</td></tr>
      {:else}
        <tr class={l.kind}>
          <td class="ln">{l.old ?? ""}</td>
          <td class="ln">{l.new ?? ""}</td>
          <td class="code"><span class="sign">{l.kind === "add" ? "+" : l.kind === "del" ? "−" : " "}</span>{l.text}</td>
        </tr>
      {/if}
    {/each}
  </tbody>
</table>

<style>
  table {
    width: 100%;
    border-collapse: collapse;
  }
  td {
    padding: 0 var(--space-2);
    vertical-align: top;
    line-height: 1.55;
  }
  .ln {
    width: 1%;
    min-width: 36px;
    text-align: right;
    color: var(--text-faint);
    user-select: none;
    white-space: nowrap;
  }
  .code {
    white-space: pre-wrap;
    word-break: break-word;
    padding-left: var(--space-1);
  }
  .sign {
    display: inline-block;
    width: 14px;
    user-select: none;
    color: var(--text-faint);
  }
  tr.add {
    background: var(--success-soft);
  }
  tr.add .sign {
    color: var(--success);
  }
  tr.del {
    background: var(--danger-soft);
  }
  tr.del .sign {
    color: var(--danger);
  }
  tr.hunk td {
    background: var(--surface-2);
    color: var(--text-muted);
    padding-top: var(--space-0_5);
    padding-bottom: var(--space-0_5);
  }
</style>
