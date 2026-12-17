<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, type Config, type Provider } from "../../lib/ipc";
  import Segmented from "./Segmented.svelte";

  let {
    cfg = $bindable(),
    providers,
    keySources = $bindable(),
    save,
  }: { cfg: Config; providers: Provider[]; keySources: Record<string, string>; save: () => void } = $props();

  let selected = $state(cfg.provider);
  let keyInput = $state("");
  let models = $state<string[]>([]);
  let fetching = $state(false);
  let fetchErr = $state("");
  let testing = $state(false);
  let testResult = $state<{ ok: boolean; text: string } | null>(null);
  let account = $state<{ installed: boolean; path: string | null; signed_in: boolean | null } | null>(null);
  let checking = $state(false);
  let signingIn = $state(false);
  let msg = $state("");

  const info = $derived(providers.find((p) => p.id === selected) ?? providers[0]);
  const active = $derived(cfg.provider === selected);
  const groups = $derived(
    ["API key", "Your account", "On this computer"].map((g) => ({ name: g, items: providers.filter((p) => p.group === g) })),
  );
  const needsKey = $derived(info.auth === "key" || info.auth === "key_or_o_auth" || info.auth === "git_hub");
  const src = $derived(keySources[info.id] ?? "none");

  function ready(p: Provider) {
    if (p.auth === "none") return true;
    if (p.auth === "account") return null;
    return (keySources[p.id] ?? "none") !== "none";
  }

  async function choose(p: Provider) {
    selected = p.id;
    testResult = null;
    models = [];
    fetchErr = "";
    msg = "";
    keyInput = "";
    account = null;
  }

  function use() {
    if (cfg.provider !== selected) {
      cfg.provider = selected;
      cfg.model = "";
      cfg.fast_model = "";
      cfg.base_url = "";
      save();
    }
  }

  async function refreshAccount() {
    checking = true;
    account = await api.accountStatus(selected);
    checking = false;
  }

  async function saveKey() {
    if (!keyInput.trim()) return;
    keySources[info.id] = await api.setKey(info.id, keyInput.trim());
    keyInput = "";
    msg = "Key saved to your system keychain.";
    use();
  }

  async function removeKey() {
    keySources[info.id] = await api.clearKey(info.id);
    msg = "Key removed.";
  }

  async function oauth() {
    signingIn = true;
    msg = "Finish signing in in your browser…";
    try {
      keySources[info.id] = await api.signInOpenRouter();
      msg = "Signed in. Your OpenRouter key is in the keychain.";
      use();
    } catch (e) {
      msg = String(e);
    }
    signingIn = false;
  }

  async function fetchModels() {
    fetching = true;
    fetchErr = "";
    try {
      models = await api.listModels(info.id, active ? cfg.base_url : "");
      if (!models.length) fetchErr = "No models returned.";
    } catch (e) {
      fetchErr = String(e);
    }
    fetching = false;
  }

  async function test() {
    use();
    testing = true;
    testResult = null;
    try {
      const r = await api.testModel($state.snapshot(cfg) as Config);
      testResult = { ok: true, text: `${r.model} answered “${r.reply || "…"}” in ${(r.ms / 1000).toFixed(1)} s` };
    } catch (e) {
      testResult = { ok: false, text: String(e) };
    }
    testing = false;
  }

  $effect(() => {
    const id = selected;
    const p = providers.find((x) => x.id === id);
    if (p && (p.auth === "account" || p.auth === "git_hub")) refreshAccount();
  });
</script>

<div class="pane">
  <div class="list">
    {#each groups as g}
      <div class="group">{g.name}</div>
      {#each g.items as p}
        <button class="prov" class:sel={selected === p.id} onclick={() => choose(p)}>
          <span class="dot" class:ok={ready(p) === true} class:unknown={ready(p) === null}></span>
          <span class="name">{p.label}</span>
          {#if cfg.provider === p.id}<span class="badge ok">In use</span>{/if}
        </button>
      {/each}
    {/each}
  </div>

  <div class="detail">
    <div class="dhead">
      <div>
        <h2>{info.label}</h2>
        <p class="note">{info.note}</p>
      </div>
      {#if active}
        <span class="badge ok">Active</span>
      {:else}
        <button class="btn primary sm" onclick={use}>Use {info.label}</button>
      {/if}
    </div>

    {#if needsKey && info.id !== "custom"}
      <section>
        <div class="label">
          API key
          {#if src === "keychain"}<span class="badge ok">Saved in keychain</span>
          {:else if src === "env"}<span class="badge ok">From {info.env_key}</span>
          {:else if src === "gh"}<span class="badge ok">From GitHub CLI</span>
          {:else}<span class="badge warn">Not set</span>{/if}
        </div>
        <div class="inline">
          <input class="field" type="password" placeholder={src === "none" ? "Paste your key" : "Paste a new key to replace it"} bind:value={keyInput} onkeydown={(e) => e.key === "Enter" && saveKey()} />
          <button class="btn" onclick={saveKey} disabled={!keyInput.trim()}>Save</button>
          {#if src === "keychain"}<button class="btn ghost" onclick={removeKey}>Remove</button>{/if}
        </div>
        <div class="links">
          {#if info.key_url}<button class="link" onclick={() => openUrl(info.key_url)}>Get a key ↗</button>{/if}
          {#if info.auth === "key_or_o_auth"}
            <span class="or">or</span>
            <button class="btn sm primary" onclick={oauth} disabled={signingIn}>{signingIn ? "Waiting for browser…" : "Sign in with OpenRouter"}</button>
          {/if}
        </div>
        {#if info.auth === "git_hub"}
          <div class="acct">
            {#if checking}<span class="badge">Checking…</span>
            {:else if account?.signed_in}<span class="badge ok">GitHub CLI signed in</span>
            {:else if account?.installed}<span class="badge warn">GitHub CLI not signed in</span>
            {:else}<span class="badge">GitHub CLI not installed</span>{/if}
            <button class="btn sm" onclick={() => api.accountAction(info.id, "signin")}>Sign in with GitHub</button>
            <button class="btn sm ghost" onclick={refreshAccount}>Refresh</button>
          </div>
        {/if}
      </section>
    {/if}

    {#if info.auth === "account"}
      <section>
        <div class="label">Account</div>
        <div class="acct">
          {#if checking}
            <span class="badge">Checking…</span>
          {:else if !account?.installed}
            <span class="badge warn">{info.exe} is not installed</span>
            <button class="btn sm primary" onclick={() => api.accountAction(info.id, "install")}>Install</button>
          {:else if account.signed_in === false}
            <span class="badge warn">Not signed in</span>
            <button class="btn sm primary" onclick={() => api.accountAction(info.id, "signin")}>Sign in</button>
          {:else}
            <span class="badge ok">{account.signed_in ? "Signed in" : "Installed"}</span>
            <button class="btn sm" onclick={() => api.accountAction(info.id, "signin")}>Sign in again</button>
          {/if}
          <button class="btn sm ghost" onclick={refreshAccount}>Refresh</button>
        </div>
        <p class="hint">
          Install: <code>{info.install}</code> · Sign in: <code>{info.sign_in}</code>. A terminal opens; follow it, then press Refresh.
          No API key is used: requests go through your own plan.
        </p>
      </section>
    {/if}

    {#if info.auth === "none" || info.id === "custom"}
      <section>
        <div class="label">Server URL</div>
        <input class="field" placeholder={info.base_url || "https://your-server/v1"} value={active ? cfg.base_url : ""} oninput={(e) => { use(); cfg.base_url = e.currentTarget.value; save(); }} />
        {#if info.id === "custom"}
          <div class="label" style="margin-top:12px">API key (optional)</div>
          <div class="inline">
            <input class="field" type="password" placeholder="Bearer token, if the server needs one" bind:value={keyInput} />
            <button class="btn" onclick={saveKey} disabled={!keyInput.trim()}>Save</button>
          </div>
        {/if}
        {#if info.key_url}<button class="link" onclick={() => openUrl(info.key_url)}>Download {info.label.replace(" (local)", "")} ↗</button>{/if}
      </section>
    {/if}

    {#if msg}<div class="msg">{msg}</div>{/if}

    <section>
      <div class="label">Model</div>
      <div class="inline">
        <input class="field" list="models" placeholder={info.default_model || "the CLI's default"} value={active ? cfg.model : ""} oninput={(e) => { use(); cfg.model = e.currentTarget.value; save(); }} />
        <datalist id="models">{#each models as m}<option value={m}></option>{/each}</datalist>
        <button class="btn" onclick={fetchModels} disabled={fetching}>{fetching ? "Fetching…" : "Fetch models"}</button>
      </div>
      {#if fetchErr}<div class="err">{fetchErr}</div>{/if}
      {#if models.length}<div class="hint">{models.length} models available. Pick one that supports images and tool calling.</div>{/if}
    </section>

    <section>
      <div class="label">Speed</div>
      <div class="inline">
        <Segmented bind:value={cfg.speed} options={[{ value: "default", label: "Default" }, { value: "fastest", label: "Fastest" }]} onchange={save} />
        <input class="field" style="flex:1" placeholder={`Fast model: ${info.fast_model || "same as above"}`} bind:value={cfg.fast_model} oninput={save} />
      </div>
      <p class="hint">Fastest uses the fast model, smaller screenshots and a shorter memory of the screen. Good for simple, quick tasks.</p>
    </section>

    <section class="testrow">
      <button class="btn primary" onclick={test} disabled={testing}>{testing ? "Testing…" : "Test connection"}</button>
      {#if testResult}
        <span class="badge" class:ok={testResult.ok} class:bad={!testResult.ok}>{testResult.ok ? "Works" : "Failed"}</span>
        <span class="tr">{testResult.text}</span>
      {/if}
    </section>
  </div>
</div>

<style>
  .pane {
    display: grid;
    grid-template-columns: 250px 1fr;
    gap: 20px;
    min-height: 0;
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .group {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-3);
    margin: 14px 10px 6px;
  }
  .group:first-child {
    margin-top: 0;
  }
  .prov {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 38px;
    padding: 0 10px;
    border-radius: 10px;
    text-align: left;
    transition: background 0.15s;
  }
  .prov:hover {
    background: var(--card-2);
  }
  .prov.sel {
    background: var(--card);
    box-shadow: inset 0 0 0 1px var(--line-2);
  }
  .prov .name {
    flex: 1;
    font-weight: 550;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--line-2);
    flex: none;
  }
  .dot.ok {
    background: var(--ok);
    box-shadow: 0 0 8px var(--ok);
  }
  .dot.unknown {
    background: var(--accent-3);
  }
  .detail {
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: var(--radius-lg);
    padding: 22px 24px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .dhead {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 6px;
  }
  h2 {
    margin: 0;
    font-size: 20px;
  }
  .note {
    margin: 4px 0 0;
    color: var(--text-2);
    line-height: 1.5;
  }
  section {
    padding: 14px 0;
    border-top: 1px solid var(--line);
  }
  .label {
    display: flex;
    align-items: center;
    gap: 10px;
    font-weight: 650;
    margin-bottom: 8px;
  }
  .inline {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .links {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 10px;
  }
  .or {
    color: var(--text-3);
    font-size: 12px;
  }
  .link {
    color: var(--accent);
    font-weight: 600;
    font-size: 13px;
    padding: 6px 0;
  }
  .acct {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 10px;
  }
  .hint {
    color: var(--text-3);
    font-size: 12.5px;
    margin: 8px 0 0;
    line-height: 1.5;
  }
  code {
    font-family: var(--mono);
    font-size: 12px;
    background: var(--card-2);
    padding: 1px 6px;
    border-radius: 5px;
  }
  .msg {
    font-size: 13px;
    color: var(--text-2);
  }
  .err {
    color: var(--bad);
    font-size: 12.5px;
    margin-top: 6px;
  }
  .testrow {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .tr {
    font-size: 13px;
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
