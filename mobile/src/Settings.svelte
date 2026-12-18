<script lang="ts">
  import { onMount } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Ball from "../../src/bar/Ball.svelte";
  import { STYLES } from "../../src/bar/balls/palette";
  import { api, isAndroid, isIOS, type AppState } from "./lib/api";

  let { st = $bindable(), section = "", onclose }: { st: AppState; section?: string; onclose: () => void } = $props();

  let key = $state("");
  let sttKey = $state("");
  let models = $state<string[]>([]);
  let modelsMsg = $state("");
  let pairLink = $state("");
  let pairMsg = $state("");
  let busy = $state(false);
  let saved = $state("");
  let timer: ReturnType<typeof setTimeout> | undefined;

  const provider = $derived(st.providers.find((p) => p.id === st.settings.provider) ?? st.providers[0]);
  const sttProvider = $derived(st.settings.stt_provider === "openai" ? "openai" : "groq");

  onMount(() => {
    if (section) document.getElementById(`s-${section}`)?.scrollIntoView({ block: "start" });
  });

  function save() {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      await api.save($state.snapshot(st.settings));
      flash("Saved");
    }, 300);
  }

  function flash(t: string) {
    saved = t;
    setTimeout(() => (saved = ""), 1400);
  }

  async function refresh() {
    st = await api.state();
  }

  async function saveKey(name: string, value: string) {
    await api.setKey(name, value);
    await refresh();
    flash(value.trim() ? "Key saved" : "Key removed");
  }

  async function loadModels() {
    modelsMsg = "Loading…";
    try {
      models = await api.listModels();
      modelsMsg = models.length ? "" : "No models listed. Type a model name.";
    } catch (e) {
      modelsMsg = String(e);
    }
  }

  async function scanCode() {
    pairMsg = "";
    try {
      const { scan, Format, checkPermissions, requestPermissions } = await import("@tauri-apps/plugin-barcode-scanner");
      let perm = await checkPermissions();
      if (perm !== "granted") perm = await requestPermissions();
      if (perm !== "granted") {
        pairMsg = "Breakpoint needs the camera to scan the code. Or paste the pairing link below.";
        return;
      }
      const r = await scan({ windowed: false, formats: [Format.QRCode] });
      await pair(r.content);
    } catch (e) {
      pairMsg = String(e).includes("cancel") ? "" : String(e);
    }
  }

  async function pair(link: string) {
    busy = true;
    try {
      const r = await api.pair(link);
      pairLink = "";
      pairMsg = `Paired with ${r.name}.`;
      await refresh();
    } catch (e) {
      pairMsg = String(e);
    }
    busy = false;
  }

  async function unpair() {
    await api.unpair();
    await refresh();
    pairMsg = "";
  }

  async function recheck() {
    st.device = await api.deviceStatus();
  }
</script>

<div class="sheet">
  <header class="sheet-head">
    <button class="back" aria-label="Back" onclick={onclose}>
      <svg viewBox="0 0 24 24"><path d="M15 6l-6 6 6 6" /></svg>
    </button>
    <h1>Settings</h1>
    <span class="saved">{saved}</span>
  </header>

  <div class="sheet-body">
    <section id="s-computer">
      <h2>My computer</h2>
      <div class="card">
        {#if st.settings.pairing}
          <div class="kv">
            <span class="dot {st.remote_connected ? 'connected' : 'disconnected'}"></span>
            <div>
              <b>{st.settings.pairing.name}</b>
              <small>{st.settings.pairing.host}:{st.settings.pairing.port} · {st.remote_connected ? "connected" : "not connected"}</small>
            </div>
          </div>
          <p class="hint">Requests you send to the computer use its own model and speech settings.</p>
          <button class="ghost wide" onclick={unpair}>Unpair</button>
        {:else}
          <p class="hint">On your computer, open Breakpoint → Settings → <b>Phone app</b>, turn it on and scan the code. Both need to be on the same Wi-Fi.</p>
          {#if isAndroid || isIOS}
            <button class="primary wide" onclick={scanCode} disabled={busy}>Scan pairing code</button>
          {/if}
          <div class="paste">
            <input placeholder="Or paste the pairing link" bind:value={pairLink} autocapitalize="off" autocomplete="off" />
            <button class="ghost" disabled={!pairLink.trim() || busy} onclick={() => pair(pairLink)}>Pair</button>
          </div>
        {/if}
        {#if pairMsg}<p class="msg">{pairMsg}</p>{/if}
      </div>
    </section>

    <section id="s-model">
      <h2>Model for this phone</h2>
      <div class="card">
        <label>
          <span>Provider</span>
          <select bind:value={st.settings.provider} onchange={() => { st.settings.model = ""; st.settings.base_url = ""; models = []; key = ""; save(); }}>
            {#each st.providers as p}
              <option value={p.id}>{p.label}{p.has_key ? " ✓" : ""}</option>
            {/each}
          </select>
        </label>
        {#if provider?.note}<p class="hint">{provider.note.replace("Runs on this computer.", "Runs on a computer on your network.")}</p>{/if}
        {#if provider?.needs_key}
          <label>
            <span>API key {provider.has_key ? "(saved)" : ""}</span>
            <div class="paste">
              <input type="password" placeholder={provider.has_key ? "••••••••  (paste to replace)" : "Paste your key"} bind:value={key} autocapitalize="off" autocomplete="off" />
              <button class="ghost" disabled={!key.trim()} onclick={async () => { await saveKey(provider.id, key); key = ""; }}>Save</button>
            </div>
          </label>
          <div class="links">
            {#if provider.key_url}<button class="link" onclick={() => openUrl(provider.key_url)}>Get a {provider.label} key</button>{/if}
            {#if provider.has_key}<button class="link danger" onclick={() => saveKey(provider.id, "")}>Remove key</button>{/if}
          </div>
        {/if}
        {#if provider?.local}
          <label>
            <span>Server URL</span>
            <input placeholder={provider.base_url ? provider.base_url.replace("localhost", "192.168.1.10") : "http://192.168.1.10:8000/v1"} bind:value={st.settings.base_url} oninput={save} autocapitalize="off" />
          </label>
          <p class="hint">“localhost” is the phone itself: use your computer's address on the Wi-Fi instead.</p>
        {/if}
        <label>
          <span>Model</span>
          <div class="paste">
            <input list="models" placeholder={provider?.default_model || "model name"} bind:value={st.settings.model} oninput={save} autocapitalize="off" />
            <button class="ghost" onclick={loadModels}>List</button>
          </div>
          <datalist id="models">
            {#each models as m}<option value={m}></option>{/each}
          </datalist>
        </label>
        {#if modelsMsg}<p class="msg">{modelsMsg}</p>{/if}
      </div>
    </section>

    <section id="s-voice">
      <h2>Voice on this phone</h2>
      <div class="card">
        <div class="seg">
          <button class:on={sttProvider === "groq"} onclick={() => { st.settings.stt_provider = "groq"; save(); }}>Groq (free)</button>
          <button class:on={sttProvider === "openai"} onclick={() => { st.settings.stt_provider = "openai"; save(); }}>OpenAI</button>
        </div>
        {#if (sttProvider === "groq" && st.settings.provider === "groq") || (sttProvider === "openai" && st.settings.provider === "openai")}
          <p class="hint">Uses your {sttProvider === "groq" ? "Groq" : "OpenAI"} model key.</p>
        {:else}
          <label>
            <span>{sttProvider === "groq" ? "Groq" : "OpenAI"} key {st.stt_keys[sttProvider] ? "(saved)" : ""}</span>
            <div class="paste">
              <input type="password" placeholder={st.stt_keys[sttProvider] ? "••••••••" : "Paste your key"} bind:value={sttKey} autocapitalize="off" />
              <button class="ghost" disabled={!sttKey.trim()} onclick={async () => { await saveKey(sttProvider, sttKey); sttKey = ""; }}>Save</button>
            </div>
          </label>
          {#if sttProvider === "groq"}<button class="link" onclick={() => openUrl("https://console.groq.com/keys")}>Get a free Groq key</button>{/if}
        {/if}
        <p class="hint">No key? Your keyboard's microphone button works too. Speaking to your computer uses the computer's own speech settings.</p>
      </div>
    </section>

    <section id="s-phone">
      <h2>Phone control</h2>
      <div class="card">
        {#if isAndroid}
          <div class="kv">
            <span class="dot {st.device.control ? 'connected' : 'disconnected'}"></span>
            <div>
              <b>{st.device.control ? "Breakpoint can see and tap the screen" : "Screen control is off"}</b>
              <small>Uses Android's accessibility service, like screen readers do.</small>
            </div>
          </div>
          {#if !st.device.control}
            <ol class="steps">
              <li>Tap <b>Turn on</b>, open <b>Breakpoint</b> (under Downloaded apps) and switch it on.</li>
              <li>If Android says the setting is restricted: tap <b>App info</b> below, then <b>⋮ → Allow restricted settings</b>, and try again. Android asks this for apps installed outside the Play Store.</li>
            </ol>
            <div class="row">
              <button class="primary" onclick={() => api.openAccessibility()}>Turn on</button>
              <button class="ghost" onclick={() => api.openAppSettings()}>App info</button>
              <button class="ghost" onclick={recheck}>Check again</button>
            </div>
          {/if}
          <p class="hint">Breakpoint reads the screen only while it's doing something you asked, never types passwords or codes, and asks before sending, paying, deleting or calling.</p>
        {:else if isIOS}
          <p class="hint">
            iPhone doesn't let apps tap other apps, so on this phone Breakpoint works through links: calls, texts, e-mail, maps, web
            pages, WhatsApp and your <b>Shortcuts</b>. Make a Shortcut for anything else (“Good night”, “Start workout”) and ask Breakpoint to run it.
          </p>
        {:else}
          <p class="hint">Phone control works on Android. This is a preview on a computer.</p>
        {/if}
        <div class="toggle-row">
          <div>
            <b>Review every step</b>
            <small>Otherwise only sending, paying, deleting and calling ask first.</small>
          </div>
          <input type="checkbox" class="switch-input" bind:checked={st.settings.review_all} onchange={save} />
        </div>
      </div>
    </section>

    <section id="s-look">
      <h2>Ball</h2>
      <div class="card balls">
        {#each STYLES as s}
          <button class="ball-pick" class:on={st.settings.ball === s.id} onclick={() => { st.settings.ball = s.id; save(); }}>
            <Ball look={s.id} state="listening" size={44} />
            <span>{s.name}</span>
          </button>
        {/each}
      </div>
    </section>

    <section id="s-instructions">
      <h2>Your instructions</h2>
      <div class="card">
        <textarea rows="3" placeholder="Things Breakpoint should always know, like “My wife is Priya” or “Reply in Hindi”." bind:value={st.settings.instructions} oninput={save}></textarea>
      </div>
    </section>

    <section>
      <h2>About</h2>
      <div class="card">
        <p class="hint">Breakpoint {st.version} · open source (MIT). Keys stay on this phone, in storage only Breakpoint can read.</p>
        <div class="links">
          <button class="link" onclick={() => openUrl("https://breakpoint-website.vercel.app")}>Website</button>
          <button class="link" onclick={() => openUrl("https://github.com/anuragstpl/breakpoint")}>GitHub</button>
        </div>
      </div>
    </section>
  </div>
</div>
