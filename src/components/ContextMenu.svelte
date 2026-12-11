<script lang="ts" module>
  export interface MenuItem {
    label: string;
    icon?: any;
    shortcut?: string;
    danger?: boolean;
    disabled?: boolean;
    /** Tooltip. */
    title?: string;
    run: () => void;
  }
  export type MenuEntry = MenuItem | "separator" | { heading: string };
</script>

<script lang="ts">
  import { onMount } from "svelte";
  let { x, y, items, onClose }: { x: number; y: number; items: MenuEntry[]; onClose: () => void } = $props();
  let el: HTMLDivElement | undefined = $state();
  let pos = $state({ left: 0, top: 0 });

  onMount(() => {
    // Where focus was when the menu opened (the File button, a tree row, the editor):
    // it goes back there when the menu closes, so keyboard users don't land on <body>.
    const opener = document.activeElement as HTMLElement | null;
    const r = el!.getBoundingClientRect();
    pos = { left: Math.min(x, innerWidth - r.width - 8), top: Math.min(y, innerHeight - r.height - 8) };
    (el!.querySelector("button:not(:disabled)") as HTMLElement | null)?.focus();
    return () => {
      const now = document.activeElement;
      // Only if focus is still in the menu (or lost with it): never steal it from
      // a dialog the chosen item opened, or from where the user clicked.
      if (opener?.isConnected && (!now || now === document.body || el?.contains(now))) opener.focus();
    };
  });

  function key(e: KeyboardEvent) {
    const buttons = [...el!.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
    const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "Escape") onClose();
    else if (e.key === "ArrowDown") buttons[(i + 1) % buttons.length]?.focus();
    else if (e.key === "ArrowUp") buttons[(i - 1 + buttons.length) % buttons.length]?.focus();
    else return;
    e.preventDefault();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onpointerdown={onClose} oncontextmenu={(e) => { e.preventDefault(); onClose(); }}></div>
<div class="menu" role="menu" tabindex="-1" bind:this={el} style:left="{pos.left}px" style:top="{pos.top}px" onkeydown={key}>
  {#each items as item}
    {#if item === "separator"}
      <div class="sep" role="separator"></div>
    {:else if "heading" in item}
      <div class="heading" role="presentation">{item.heading}</div>
    {:else}
      <button role="menuitem" title={item.title} class:danger={item.danger} disabled={item.disabled} onclick={() => { onClose(); item.run(); }}>
        <span class="icon">{#if item.icon}<item.icon size={14} />{/if}</span>
        <span class="label">{item.label}</span>
        {#if item.shortcut}<span class="sc">{item.shortcut}</span>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
  }
  .menu {
    position: fixed;
    z-index: 61;
    min-width: 210px;
    max-width: 340px;
    max-height: calc(100vh - 16px);
    overflow-y: auto;
    padding: var(--space-1);
    background: var(--surface-raised);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--shadow-md);
    animation: pop-in var(--dur-fast) var(--ease);
  }
  button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    height: 30px;
    padding: 0 var(--space-2);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  button:hover,
  button:focus-visible {
    background: var(--accent-soft);
    outline: none;
  }
  button:active {
    background: var(--pressed);
  }
  button:disabled {
    opacity: 0.45;
    cursor: default;
    background: transparent;
  }
  .danger {
    color: var(--danger);
  }
  .icon {
    width: 16px;
    display: grid;
    place-items: center;
    color: var(--text-muted);
  }
  .danger .icon {
    color: var(--danger);
  }
  .label {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .heading {
    padding: var(--space-1) var(--space-2) var(--space-0_5);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .sc {
    color: var(--text-faint);
    font-size: var(--text-sm);
  }
  .sep {
    height: 1px;
    margin: var(--space-1) var(--space-1_5);
    background: var(--border);
  }
</style>
