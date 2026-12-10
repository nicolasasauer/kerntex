<script lang="ts">
  import { FONT_MIN, FONT_MAX } from "../lib/settingsRules";
  import Modal from "./Modal.svelte";
  import { settings } from "../lib/settings.svelte";
  import { ui, isMac, fmt } from "../lib/commands.svelte";
  import { ws } from "../lib/workspace.svelte";
  import type { Engine, ProjectSettings, TexFlavor } from "../lib/types";
  import { APP_VERSION } from "../lib/about";
  import { mcp, agentName } from "../lib/mcp.svelte";
  import { isTauri } from "../lib/api";
  import { platform } from "../lib/platform.svelte";
  import { zotero, connectZoteroWeb, disconnectZoteroWeb, NEW_KEY_URL } from "../lib/zotero.svelte";
  import { openUrl, toAppError } from "../lib/api";

  let zKey = $state("");
  let zConnecting = $state(false);
  let zError = $state<string | null>(null);
  let zForm = $state(false);

  async function zConnect() {
    zConnecting = true;
    zError = null;
    try {
      await connectZoteroWeb(zKey);
      zKey = "";
      zForm = false;
    } catch (e) {
      const err = toAppError(e);
      zError = [err.title, err.hint].filter(Boolean).join(" — ");
    } finally {
      zConnecting = false;
    }
  }

  const p = $derived(ws.project);

  function setProjectEngine(v: string) {
    ws.updateProjectSettings({ engine: v === "default" ? undefined : (v as Engine) });
  }
  function setProjectFlavor(v: string) {
    ws.updateProjectSettings({ flavor: v === "default" ? undefined : (v as TexFlavor) });
  }
  async function setShellEscape(input: HTMLInputElement) {
    if (input.checked) {
      // Unchecked again until the user confirms the warning.
      input.checked = false;
      input.checked = await ws.allowShellEscape();
    } else {
      ws.disallowShellEscape();
    }
    ws.compile();
  }
  function setSpellLanguage(v: string) {
    ws.updateProjectSettings({ spellLanguage: v === "default" ? undefined : (v as ProjectSettings["spellLanguage"]) });
  }
</script>

<Modal title="Settings" width={560} onClose={() => (ui.settings = false)}>
  <div class="body">
    <section>
      <h3>Appearance</h3>
      <div class="row">
        <label for="theme">Theme</label>
        <div class="seg" id="theme" role="radiogroup" aria-label="Theme">
          {#each [["system", "System"], ["light", "Light"], ["dark", "Dark"]] as [v, l]}
            <button role="radio" aria-checked={settings.theme === v} class:on={settings.theme === v} onclick={() => (settings.theme = v as typeof settings.theme)}>{l}</button>
          {/each}
        </div>
      </div>
      <div class="row">
        <label for="fs">Editor font size</label>
        <div class="num">
          <input id="fs" type="range" min={FONT_MIN} max={FONT_MAX} bind:value={settings.fontSize} />
          <span>{settings.fontSize}px</span>
        </div>
      </div>
      <div class="row">
        <label for="wrap">Wrap long lines</label>
        <input id="wrap" type="checkbox" class="switch" bind:checked={settings.wrap} />
      </div>
      <div class="row">
        <label for="acc">Accept suggestion with <small>With Tab, Enter always starts a new line</small></label>
        <select id="acc" class="input" bind:value={settings.completionAccept}>
          <option value="tab">Tab</option>
          <option value="enter">Enter</option>
          <option value="both">Tab or Enter</option>
        </select>
      </div>
      <div class="row">
        <label for="spell">Check spelling <small>German and English, in LaTeX files</small></label>
        <input id="spell" type="checkbox" class="switch" bind:checked={settings.spellcheck} />
      </div>
      {#if isTauri && !platform.mobile && !isMac}
        <div class="row">
          <label for="menubar">Show menu bar <small>File, Edit, View … — every action is also in the command palette ({fmt("Mod+K")})</small></label>
          <input id="menubar" type="checkbox" class="switch" bind:checked={settings.menuBar} />
        </div>
      {/if}
    </section>

    <section>
      <h3>Compiling</h3>
      <div class="row">
        <label for="cos">Compile when saving <small>{"Ctrl+S saves all files, then compiles"}</small></label>
        <input id="cos" type="checkbox" class="switch" bind:checked={settings.compileOnSave} />
      </div>
      <div class="row">
        <label for="as">Autosave <small>Saves shortly after you stop typing</small></label>
        <input id="as" type="checkbox" class="switch" bind:checked={settings.autosave} />
      </div>
      {#if settings.autosave && settings.compileOnSave}
        <div class="row">
          <label for="ac">Compile on autosave <small>Long builds wait for Ctrl+S</small></label>
          <select id="ac" class="input" bind:value={settings.autoCompile}>
            <option value="fast">Only for quick documents (under 5 s)</option>
            <option value="always">Always</option>
            <option value="off">Never</option>
          </select>
        </div>
      {/if}
      {#if settings.autosave}
        <div class="row">
          <label for="asd">Autosave delay</label>
          <select id="asd" class="input" bind:value={settings.autosaveDelayMs}>
            <option value={800}>0.8 s</option>
            <option value={1500}>1.5 s</option>
            <option value={3000}>3 s</option>
            <option value={5000}>5 s</option>
          </select>
        </div>
      {/if}
      {#if platform.mobile}
      <p class="engines muted">LaTeX: {ws.engines?.tectonicVersion ?? "Tectonic"} (built in, downloads the packages a document uses) · Typst {ws.engines?.typstVersion ?? ""}</p>
      {:else}
      <div class="row">
        <label for="eng">Default engine <small>For projects without their own choice</small></label>
        <select id="eng" class="input" bind:value={settings.engine}>
          <option value="tectonic">Tectonic (built in, downloads packages)</option>
          <option value="latexmk">latexmk (your TeX Live / MiKTeX)</option>
        </select>
      </div>
      {#if settings.engine === "latexmk"}
        <div class="row">
          <label for="fl">LaTeX flavor</label>
          <select id="fl" class="input" bind:value={settings.flavor}>
            <option value="pdflatex">pdfLaTeX</option>
            <option value="xelatex">XeLaTeX</option>
            <option value="lualatex">LuaLaTeX</option>
          </select>
        </div>
      {/if}
      <p class="engines muted">
        Tectonic: {ws.engines?.tectonic ? "found" : "not found"} · latexmk: {ws.engines?.latexmk ? "found" : "not found"}
      </p>
      {/if}
    </section>

    <section>
      <h3>Zotero</h3>
      {#if !platform.mobile || zotero.account}
      <div class="row">
        <label for="zsearch">Search Zotero while citing <small>{platform.mobile ? "\\cite{ and @ also list your online Zotero library" : "\\cite{ and @ also list your Zotero library (Zotero with Better BibTeX running)"}</small></label>
        <input id="zsearch" type="checkbox" class="switch" bind:checked={settings.zoteroSearch} />
      </div>
      {/if}
      <div class="row">
        <label for="zbib">Add cited references to the .bib <small>Entries you cite from Zotero go into the project's .bib file</small></label>
        <input id="zbib" type="checkbox" class="switch" bind:checked={settings.zoteroAutoBib} />
      </div>
      <div class="row">
        <label for="zweb">Online library (zotero.org) <small>{zotero.account
          ? `Connected as ${zotero.account.username || `user ${zotero.account.userId}`} — used when Zotero isn't running here`
          : platform.mobile ? "Optional: cite from your synced Zotero library" : "Optional: for when Zotero isn't running on this computer"}</small></label>
        {#if zotero.account}
          <button id="zweb" class="btn" onclick={() => disconnectZoteroWeb()}>Disconnect</button>
        {:else if !zForm}
          <button id="zweb" class="btn" onclick={() => (zForm = true)}>Connect…</button>
        {/if}
      </div>
      {#if zForm && !zotero.account}
        <div class="zform">
          <p class="muted">
            KernTeX needs a read-only API key. <button class="link" onclick={() => openUrl(NEW_KEY_URL)}>Create one on zotero.org</button>
            (“Save Key”), then paste it here. Search terms and the key go to zotero.org only while Zotero isn't running on this device; the key stays on this device.
          </p>
          <div class="zrow">
            <input class="input" type="password" placeholder="API key" autocomplete="off" spellcheck="false" bind:value={zKey}
              onkeydown={(e) => e.key === "Enter" && zKey.trim() && void zConnect()} />
            <button class="btn primary" disabled={!zKey.trim() || zConnecting} onclick={zConnect}>{zConnecting ? "Checking…" : "Connect"}</button>
            <button class="btn" onclick={() => { zForm = false; zError = null; }}>Cancel</button>
          </div>
          {#if zError}<p class="error">{zError}</p>{/if}
        </div>
      {/if}
    </section>

    <section>
      <h3>Git</h3>
      <div class="row">
        <label for="afetch">Check for new commits <small>Asks the remote in the background and offers to pull; never changes your files</small></label>
        <input id="afetch" type="checkbox" class="switch" bind:checked={settings.autoFetch} />
      </div>
    </section>

    {#if !platform.mobile}
    <section>
      <h3>AI assistants</h3>
      <div class="row">
        <label for="mcp-open">Claude, Cursor, VS Code … <small>{mcp.clients.length > 0 ? `${agentName()} connected` : settings.mcpEnabled ? "Allowed — no assistant connected" : "Off"}</small></label>
        <button id="mcp-open" class="btn" onclick={() => { ui.settings = false; mcp.dialog = true; }}>Set up…</button>
      </div>
    </section>
    {/if}

    {#if p}
      <section>
        <h3>This project <small class="muted">saved in .kerntex/project.json</small></h3>
        <div class="row">
          <label for="pmain">Main file</label>
          <span class="mono">{ws.mainFile ?? "—"}</span>
        </div>
        {#if ws.isTypst}
          <div class="row">
            <span>Engine</span>
            <span>Typst {ws.engines?.typstVersion ?? ""} <small class="muted">built in — Typst documents always use it</small></span>
          </div>
        {:else if !platform.mobile}
        <div class="row">
          <label for="peng">Engine</label>
          <select id="peng" class="input" value={p.settings.engine ?? "default"} onchange={(e) => setProjectEngine(e.currentTarget.value)}>
            <option value="default">Use default ({p.hints.hasLatexmkrc ? "latexmk — latexmkrc found" : settings.engine})</option>
            <option value="tectonic">Tectonic</option>
            <option value="latexmk">latexmk</option>
          </select>
        </div>
        {#if ws.engine === "latexmk"}
          <div class="row">
            <label for="pfl">Flavor</label>
            <select id="pfl" class="input" value={p.settings.flavor ?? "default"} onchange={(e) => setProjectFlavor(e.currentTarget.value)}>
              <option value="default">Use default ({p.hints.flavor ? `${p.hints.flavor} — from % !TEX program` : settings.flavor})</option>
              <option value="pdflatex">pdfLaTeX</option>
              <option value="xelatex">XeLaTeX</option>
              <option value="lualatex">LuaLaTeX</option>
            </select>
          </div>
          <div class="row">
            <label for="pshell">Allow shell escape <small>Lets documents run programs while compiling (minted needs it). Only for documents you trust; on this computer only.</small></label>
            <input id="pshell" type="checkbox" class="switch" checked={ws.shellEscapeAllowed} onchange={(e) => setShellEscape(e.currentTarget)} />
          </div>
        {/if}
        <div class="row">
          <label for="pspell">Spelling language <small>Automatic uses babel / polyglossia; % !TEX spellcheck = de-DE in a file wins</small></label>
          <select id="pspell" class="input" value={p.settings.spellLanguage ?? "default"} onchange={(e) => setSpellLanguage(e.currentTarget.value)}>
            <option value="default">Automatic</option>
            <option value="de-DE">German</option>
            <option value="en-US">English</option>
            <option value="off">Off for this project</option>
          </select>
        </div>
        {/if}
      </section>
    {/if}
    <footer>
      <button class="about" onclick={() => { ui.settings = false; ui.about = true; }}>About KernTeX {APP_VERSION}</button>
    </footer>
  </div>
</Modal>

<style>
  .body {
    padding: 4px 20px 20px;
    overflow: auto;
  }
  section {
    padding: 10px 0;
    border-bottom: 1px solid var(--border);
  }
  section:last-child {
    border-bottom: none;
  }
  h3 {
    margin: 6px 0 8px;
    font-size: 12px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 40px;
  }
  :global(html.mobile) .row {
    flex-wrap: wrap;
    gap: 6px 16px;
  }
  :global(html.mobile) .row select {
    max-width: 100%;
  }
  label {
    display: flex;
    flex-direction: column;
  }
  label small {
    color: var(--text-muted);
    font-size: 12px;
  }
  select.input {
    max-width: 290px;
  }
  .seg {
    display: flex;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--surface-2);
  }
  .seg button {
    height: 26px;
    padding: 0 12px;
    border: none;
    border-radius: 6px;
    background: transparent;
    cursor: pointer;
    color: var(--text-muted);
    transition: background var(--dur) var(--ease);
  }
  .seg button:active {
    transform: scale(0.97);
  }
  .seg button.on {
    background: var(--surface-raised);
    color: var(--text);
    box-shadow: var(--shadow-sm);
    font-weight: 600;
  }
  .num {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .num span {
    width: 36px;
    font-variant-numeric: tabular-nums;
  }
  .engines {
    font-size: 12px;
    margin: 8px 0 0;
  }
  .zform {
    padding: 4px 0 8px;
  }
  .zform p {
    margin: 0 0 8px;
    font-size: 12px;
    line-height: 1.5;
  }
  .zrow {
    display: flex;
    gap: 8px;
  }
  .zrow input {
    flex: 1;
    min-width: 0;
  }
  .zform .error {
    color: var(--danger);
    margin: 8px 0 0;
  }
  .link {
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  footer {
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }
  .about {
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    cursor: pointer;
    font: inherit;
  }
  .about:hover {
    text-decoration: underline;
  }
  .mono {
    font-family: var(--font-mono);
  }
</style>
