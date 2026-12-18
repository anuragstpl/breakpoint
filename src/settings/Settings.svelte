<script lang="ts">
  import { onMount } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, applyTheme, on, prettyHotkey, type AppState, type Config, type HistoryItem } from "../lib/ipc";
  import Toggle from "./parts/Toggle.svelte";
  import Row from "./parts/Row.svelte";
  import Segmented from "./parts/Segmented.svelte";
  import HotkeyInput from "./parts/HotkeyInput.svelte";
  import ModelPane from "./parts/ModelPane.svelte";
  import WhisperModels from "./parts/WhisperModels.svelte";
  import Ball from "../bar/Ball.svelte";
  import { STYLES } from "../bar/balls/palette";
  import type { SttModel, RemoteInfo } from "../lib/ipc";

  type Tab = "model" | "voice" | "control" | "look" | "commands" | "phone" | "history" | "about";
  const tabs: { id: Tab; label: string; icon: string }[] = [
    { id: "model", label: "Model", icon: "M12 2a4 4 0 0 1 4 4v1h1a3 3 0 0 1 3 3v1a3 3 0 0 1-2 2.8V15a5 5 0 0 1-5 5h-2a5 5 0 0 1-5-5v-1.2A3 3 0 0 1 4 11v-1a3 3 0 0 1 3-3h1V6a4 4 0 0 1 4-4zM9 12h.01M15 12h.01" },
    { id: "voice", label: "Voice", icon: "M12 2a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V5a3 3 0 0 1 3-3zM5 11a7 7 0 0 0 14 0M12 18v3" },
    { id: "control", label: "Control & safety", icon: "M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6zM9 12l2 2 4-4" },
    { id: "look", label: "Appearance", icon: "M12 3a9 9 0 1 0 9 9c0-1.7-1.3-2-2.5-2H16a2 2 0 0 1-2-2V6.5C14 5 13.5 3 12 3zM7.5 11.5h.01M9.5 7.5h.01M14.5 7.5h.01" },
    { id: "commands", label: "Commands", icon: "M4 17l6-6-6-6M12 19h8" },
    { id: "phone", label: "Phone app", icon: "M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zM11 18h2" },
    { id: "history", label: "History", icon: "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5M12 7v5l3 3" },
    { id: "about", label: "About", icon: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20zM12 16v-4M12 8h.01" },
  ];

  let st = $state<AppState | null>(null);
  let cfg = $state<Config | null>(null);
  let tab = $state<Tab>("model");
  let saved = $state(false);
  let saveErr = $state("");
  let sttKey = $state("");
  let speechifyKey = $state("");
  let whisper = $state<SttModel[]>([]);
  let history = $state<HistoryItem[]>([]);
  let keySources = $state<Record<string, string>>({});
  let timer: ReturnType<typeof setTimeout> | undefined;
  let remote = $state<RemoteInfo | null>(null);
  let remoteBusy = $state(false);
  let remoteCopied = $state(false);

  async function loadRemote() {
    try {
      remote = await api.remoteInfo();
    } catch (e) {
      remote = { enabled: !!cfg?.remote_enabled, connected: 0, error: String(e) };
    }
  }

  async function toggleRemote(on: boolean) {
    if (!cfg) return;
    remoteBusy = true;
    cfg.remote_enabled = on;
    try {
      await api.setRemote(on);
    } catch (e) {
      saveErr = String(e);
    }
    await loadRemote();
    remoteBusy = false;
  }

  async function resetRemote() {
    remoteBusy = true;
    try {
      await api.resetRemote();
    } catch (e) {
      saveErr = String(e);
    }
    await loadRemote();
    remoteBusy = false;
  }

  async function copyRemote() {
    if (!remote?.link) return;
    await navigator.clipboard.writeText(remote.link);
    remoteCopied = true;
    setTimeout(() => (remoteCopied = false), 1500);
  }

  $effect(() => {
    if (tab === "phone") loadRemote();
  });

  function save() {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      if (!cfg) return;
      try {
        await api.saveConfig($state.snapshot(cfg) as Config);
        applyTheme(cfg);
        saveErr = "";
        saved = true;
        setTimeout(() => (saved = false), 1200);
      } catch (e) {
        saveErr = String(e);
      }
    }, 350);
  }

  async function finishOnboarding() {
    if (!cfg) return;
    cfg.onboarded = true;
    save();
  }

  const accents = ["#7c5cff", "#3b82f6", "#06b6d4", "#10b981", "#f59e0b", "#ef4444", "#ec4899", "#a3a3a3"];
  const isMac = $derived(st?.platform === "macos");

  const sttUsing = $derived.by(() => {
    if (!cfg || !st) return "";
    const has = (p: string) => (keySources[p] ?? "none") !== "none";
    const local = whisper.find((m) => m.downloaded && m.id === cfg!.stt_local_model) ?? whisper.find((m) => m.downloaded);
    switch (cfg.stt_provider) {
      case "speechify": return has("speechify") ? "Speechify" : "Speechify (add your key below)";
      case "local": return local ? `Whisper ${local.label}, on this computer` : "download a model below";
      case "openai": return has("openai") ? "OpenAI" : "OpenAI (no key yet)";
      case "groq": return has("groq") ? "Groq" : "Groq (no key yet)";
      case "custom": return cfg.stt_base_url ? cfg.stt_base_url : "set a server URL";
      default: return has("groq") ? "Groq Whisper (your Groq key)" : has("openai") ? "OpenAI Whisper (your OpenAI key)" : has("speechify") ? "Speechify (your Speechify key)" : local ? `Whisper ${local.label}, on this computer (free, offline)` : "none: add a Groq, OpenAI or Speechify key, or download a free model below";
    }
  });

  onMount(() => {
    api.state().then((s) => {
      st = s;
      cfg = s.config;
      history = s.history;
      keySources = s.key_sources;
      applyTheme(s.config);
    });
    const u = [
      on<HistoryItem[]>("history", (h) => (history = h)),
      on<{ kind: string; data: number }>("agent", (e) => {
        if (e.kind === "phone" && remote) remote.connected = e.data;
      }),
      // The bar changes its own placement (drag, minimise): keep this copy in step.
      on<Config>("config", (c) => {
        if (!cfg) return;
        cfg.bar_position = c.bar_position;
        cfg.bar_x = c.bar_x;
        cfg.bar_y = c.bar_y;
        cfg.bar_minimized = c.bar_minimized;
      }),
    ];
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onScheme = () => cfg && applyTheme(cfg);
    mq.addEventListener("change", onScheme);
    return () => {
      u.forEach((p) => p.then((f) => f()));
      mq.removeEventListener("change", onScheme);
    };
  });

  const isLinux = $derived(st?.platform === "linux");
  const phoneApp = $derived(isMac ? "FaceTime" : isLinux ? "your calling app" : "Phone Link");
  let phoneMsg = $state("");
  const contactCount = $derived(
    (cfg?.phone_contacts ?? "").split("\n").filter((l) => /[=:,]/.test(l) && (l.match(/\d/g)?.length ?? 0) >= 3).length,
  );

  // Contacts exported from a phone or Google/iCloud Contacts (.vcf): keep each name and its first number.
  async function importContacts(e: Event) {
    const input = e.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    if (!file || !cfg) return;
    const text = (await file.text()).replace(/\r?\n[ \t]/g, "");
    const have = new Set(cfg.phone_contacts.split("\n").map((l) => l.split(/[=:,]/)[0].trim().toLowerCase()).filter(Boolean));
    const lines: string[] = [];
    for (const card of text.split(/BEGIN:VCARD/i).slice(1)) {
      const name = card.match(/^FN(?:;[^:\n]*)?:(.+)$/im)?.[1]?.trim().replace(/\\,/g, " ").replace(/[=:,]/g, " ").replace(/\s+/g, " ");
      const tel = card.match(/^(?:item\d+\.)?TEL(?:;[^:\n]*)?:(.+)$/im)?.[1]?.trim().replace(/^tel:/i, "");
      if (!name || !tel || (tel.match(/\d/g)?.length ?? 0) < 3 || have.has(name.toLowerCase())) continue;
      have.add(name.toLowerCase());
      lines.push(`${name} = ${tel}`);
    }
    cfg.phone_contacts = [cfg.phone_contacts.trim(), ...lines].filter(Boolean).join("\n");
    save();
    phoneMsg = lines.length ? `Added ${lines.length} contact${lines.length === 1 ? "" : "s"}.` : "No new contacts with a phone number in that file.";
  }

  const instant = [
    ["Phone", "“call Mom”, “dial 98765 43210”, “give Sam a call” (asks for your OK first)"],
    ["Scroll", "“scroll down”, “scroll up a lot”, “go to the top”, “page down”"],
    ["Zoom", "“zoom in”, “make it bigger”, “zoom out”, “reset zoom”"],
    ["Tabs & windows", "“new tab”, “close the tab”, “next tab”, “reopen tab”, “minimize”, “show the desktop”, “switch windows”"],
    ["Editing", "“copy”, “paste”, “cut”, “undo”, “redo”, “select all”, “save”, “print”, “press enter”"],
    ["Media", "“volume up”, “mute”, “play”, “pause”, “next song”"],
    ["Apps & web", "“open Chrome”, “open my downloads”, “go to github.com”, “search for rust tutorials”"],
    ["Dictation", "“type hello world”, “write see you at 3”"],
    ["Repeat", "“again”, “more”, “a little more” within 15 seconds"],
    ["Controls", "“click Save”, “open the File menu”, “go to the Inbox tab” (Windows, pressed directly)"],
    ["While it works", "talk to change the plan · “stop” · “yes” / “no, send it to Alex” at a review"],
    ["Session", "“new chat” · “quit Breakpoint”"],
  ];
</script>

{#if cfg && st}
  <div class="app">
    <aside>
      <div class="brand">
        <img src="/logo.svg" alt="" />
        <div>
          <div class="bn">Breakpoint</div>
          <div class="bv">v{st.version}</div>
        </div>
      </div>
      <nav>
        {#each tabs as t}
          <button class:on={tab === t.id} onclick={() => (tab = t.id)}>
            <svg viewBox="0 0 24 24"><path d={t.icon} /></svg>
            {t.label}
          </button>
        {/each}
      </nav>
      <div class="foot">
        <div class="hk">Summon <kbd>{prettyHotkey(cfg.hotkey)}</kbd></div>
        <div class="save" class:show={saved}>Saved</div>
        {#if saveErr}<div class="saveerr">{saveErr}</div>{/if}
      </div>
    </aside>

    <main>
      {#if !cfg.onboarded}
        <div class="hero">
          <div class="hero-text">
            <h1>Tell your computer what to do.<br /><span>Watch it happen.</span></h1>
            <p>
              Breakpoint sees your screen and uses your mouse and keyboard for you. Pick the AI it thinks with:
              an API key, an account you already have, or a model running on this computer.
            </p>
          </div>
          <button class="btn primary" onclick={finishOnboarding}>I'm set up</button>
        </div>
      {/if}

      {#if tab === "model"}
        <header><h1>Model</h1><p>Any vision model with tool calling works. Keys are stored in your OS keychain, never in a file.</p></header>
        <ModelPane bind:cfg={cfg} providers={st.providers} bind:keySources save={save} />
      {:else if tab === "voice"}
        <header><h1>Voice</h1><p>Talk to Breakpoint. It acts when you pause, and you can talk while it works to steer it.</p></header>
        <div class="card">
          <Row title="Listen for my voice" desc="The orb at the top of the screen glows while it listens. Turn the mic off any time from the bar or tray.">
            <Toggle bind:checked={cfg.voice_enabled} onchange={save} />
          </Row>
          <Row title="When to listen">
            <Segmented bind:value={cfg.voice_mode} options={[{ value: "always", label: "Always (hands-free)" }, { value: "push", label: "After the shortcut" }]} onchange={save} />
          </Row>
          <Row title="Wake word" desc={`In a room with other people, only start a task when a sentence begins with “${cfg.wake_phrase}”.`}>
            <input class="field small" bind:value={cfg.wake_phrase} oninput={save} />
            <Toggle bind:checked={cfg.wake_word} onchange={save} />
          </Row>
          <Row title="Microphone sensitivity" desc="Higher picks up quieter speech; lower ignores more background noise.">
            <input type="range" min="0" max="1" step="0.05" bind:value={cfg.mic_sensitivity} oninput={save} />
          </Row>
          <Row title="Speak replies" desc="Read the answer aloud with your system voice when you asked by voice.">
            <Toggle bind:checked={cfg.speak_replies} onchange={save} />
          </Row>
        </div>
        <h3>Speech to text</h3>
        <div class="card">
          <Row title="Service" desc={`Using: ${sttUsing}`}>
            <select class="field small2" bind:value={cfg.stt_provider} onchange={save}>
              <option value="auto">Automatic</option>
              <option value="local">On this computer (Whisper, free)</option>
              <option value="groq">Groq Whisper (fast, free tier)</option>
              <option value="openai">OpenAI Whisper</option>
              <option value="speechify">Speechify</option>
              <option value="custom">Custom server</option>
            </select>
          </Row>
          {#if cfg.stt_provider === "speechify" || cfg.stt_provider === "auto"}
            <Row title="Speechify key" desc={keySources["speechify"] === "env" ? "Using SPEECHIFY_API_KEY from the environment." : "Stored in your OS keychain."}>
              <input class="field small2" type="password" placeholder={keySources["speechify"] && keySources["speechify"] !== "none" ? "saved" : "paste your key"} bind:value={speechifyKey} />
              {#if keySources["speechify"] === "keychain" && !speechifyKey}
                <button class="btn sm ghost" onclick={async () => { keySources["speechify"] = await api.clearKey("speechify"); }}>Remove</button>
              {:else}
                <button class="btn sm" disabled={!speechifyKey.trim()} onclick={async () => { keySources["speechify"] = await api.setKey("speechify", speechifyKey); speechifyKey = ""; }}>Save</button>
              {/if}
            </Row>
          {/if}
          {#if cfg.stt_provider === "auto" || cfg.stt_provider === "local"}
            <div class="local">
              <div class="local-head">
                <strong>Whisper on this computer</strong>
                <span>Free and private: audio never leaves your PC. Download one model; Base is plenty for commands.</span>
              </div>
              <WhisperModels bind:models={whisper} bind:selected={cfg.stt_local_model} onchange={save} />
            </div>
          {/if}
          {#if cfg.stt_provider !== "local"}
          <Row title="Model" desc="Leave empty for the service's default (homer-1.0 on Speechify) (whisper-large-v3-turbo on Groq, whisper-1 on OpenAI).">
            <input class="field small2" placeholder="default" bind:value={cfg.stt_model} oninput={save} />
          </Row>
          {/if}
          <Row title="Language" desc="An ISO code like en, hi, es, de. Empty detects it. English-only Whisper models always use en.">
            <input class="field small" placeholder="auto" bind:value={cfg.stt_language} oninput={save} />
          </Row>
          {#if cfg.stt_provider === "custom"}
            <Row title="Server URL" desc="Any OpenAI-compatible /audio/transcriptions server, e.g. a local faster-whisper server.">
              <input class="field small2" placeholder="http://localhost:8000/v1" bind:value={cfg.stt_base_url} oninput={save} />
            </Row>
            <Row title="Server key">
              <input class="field small2" type="password" placeholder={keySources["stt"] === "keychain" ? "saved" : "optional"} bind:value={sttKey} />
              <button class="btn sm" onclick={async () => { keySources["stt"] = await api.setKey("stt", sttKey); sttKey = ""; }}>Save</button>
            </Row>
          {/if}
          <Row title="Vocabulary" desc="Names and words to spell right, separated by commas: Priya, Kubernetes, Breakpoint.">
            <input class="field small2" placeholder="Priya, Kubernetes" bind:value={cfg.stt_vocabulary} oninput={save} />
          </Row>
          <div class="mappings">
            <div class="local-head">
              <strong>Spoken shortcuts</strong>
              <span>Say a phrase, get the text. One per line, like <code>my email = sam@acme.com</code>.</span>
            </div>
            <textarea class="field" rows="3" placeholder={"my email = sam@acme.com\ncalendly link = https://calendly.com/me"} bind:value={cfg.stt_mappings} oninput={save}></textarea>
          </div>
          {#if cfg.stt_provider !== "local"}
            <p class="hint">Online voice uses the same keys as models: add a Groq or OpenAI key on the Model page (you don't have to use that provider as your model).</p>
          {/if}
        </div>
      {:else if tab === "control"}
        <header><h1>Control & safety</h1><p>You are always in charge. Stop with Esc twice, the Stop button, the shortcut, or by saying “stop”.</p></header>
        <div class="card">
          <Row title="Shortcut" desc="Summons the bar and listens for your next sentence. Press it again to stop a task.">
            <HotkeyInput bind:value={cfg.hotkey} onchange={save} />
          </Row>
          <Row title="Cursor speed" desc={`${cfg.mouse_speed.toFixed(2)} s per move. 0 is instant; slower is easier to follow.`}>
            <input type="range" min="0" max="1" step="0.05" bind:value={cfg.mouse_speed} oninput={save} />
          </Row>
          <Row title="Pause when I use the mouse or keyboard" desc="Take the mouse back at any time; it carries on once you stop.">
            <Toggle bind:checked={cfg.mouse_interrupt} onchange={save} />
          </Row>
          <Row title="Emergency stop in screen corners" desc="Slam the cursor into any corner of the screen to stop.">
            <Toggle bind:checked={cfg.corner_failsafe} onchange={save} />
          </Row>
          <Row title="Review every action" desc="By default only sending, posting, paying, deleting and similar steps wait for your Allow.">
            <Toggle bind:checked={cfg.confirm_all_actions} onchange={save} />
          </Row>
          <Row title="Use my selected text" desc="When you press the shortcut, any text you had selected goes with your request.">
            <Toggle bind:checked={cfg.grab_selection} onchange={save} />
          </Row>
          {#if !isMac && !isLinux}
            <Row title="Read the controls on screen" desc={st.uia ? "Uses Windows UI Automation to press buttons by name: faster and exact. Password fields are never read." : "UI Automation is not available on this system."}>
              <Toggle bind:checked={cfg.use_ui_automation} onchange={save} disabled={!st.uia} />
            </Row>
          {/if}
          <Row title="Type by pasting" desc="Puts text in through the clipboard (and restores it): fast and exact. Turn off for apps that block pasting; Breakpoint then types key by key.">
            <Toggle bind:checked={cfg.type_by_paste} onchange={save} />
          </Row>
        </div>
        <h3>Your rules</h3>
        <div class="card">
          <textarea class="field" rows="4" placeholder="Rules for every task, e.g. “Answer in Hindi.” “Use Firefox, not Edge.” “Never close my editor.”" bind:value={cfg.instructions} oninput={save}></textarea>
        </div>
        <h3>Advanced</h3>
        <div class="card">
          <Row title="Most steps per task"><input class="field small" type="number" min="1" max="200" bind:value={cfg.max_steps} oninput={save} /></Row>
          <Row title="Screenshot width" desc="Pixels the model sees. Wider is sharper and slower."><input class="field small" type="number" min="640" max="2560" step="64" bind:value={cfg.screenshot_max_width} oninput={save} /></Row>
          <Row title="Coordinate grid" desc="A faint labelled grid on screenshots improves click accuracy."><Toggle bind:checked={cfg.grid} onchange={save} /></Row>
          <Row title="Screenshots kept in memory"><input class="field small" type="number" min="1" max="6" bind:value={cfg.keep_screenshots} oninput={save} /></Row>
          <Row title="Most wait for the screen to settle (s)"><input class="field small" type="number" min="0.3" max="10" step="0.1" bind:value={cfg.settle_seconds} oninput={save} /></Row>
        </div>
      {:else if tab === "look"}
        <header><h1>Appearance</h1><p>Make Breakpoint yours.</p></header>
        <div class="card">
          <Row title="Theme">
            <Segmented bind:value={cfg.theme} options={[{ value: "system", label: "System" }, { value: "dark", label: "Dark" }, { value: "light", label: "Light" }]} onchange={save} />
          </Row>
          <Row title="Accent colour" desc="Used for the orb, pointer and drawings.">
            <div class="swatches">
              {#each accents as a}
                <button class="sw" class:on={cfg.accent === a} style="background:{a}" aria-label={a} onclick={() => { cfg!.accent = a; save(); }}></button>
              {/each}
              <input type="color" bind:value={cfg.accent} oninput={save} />
            </div>
          </Row>
          <Row title="Compact bar" desc="Keep the bar a small pill: messages show inside it and it never unfolds over your windows. It still opens to ask before a sensitive step.">
            <Toggle bind:checked={cfg.bar_compact} onchange={save} />
          </Row>
          <Row title="Fold into a ball when idle" desc="While nothing is happening the bar is a glowing 3D ball: green when listening, red when the microphone is off. It opens when you speak, while it works and to show an answer.">
            <Toggle bind:checked={cfg.bar_auto_ball} onchange={save} />
          </Row>
          <Row stack title="Ball style" desc="How the ball looks. Each one is green while listening, reacts to your voice, turns amber while working and red when muted.">
            <div class="ball-grid" role="radiogroup" aria-label="Ball style">
              {#each STYLES as s (s.id)}
                <button
                  class="ball-pick"
                  class:on={(cfg.bar_ball_style || "globe") === s.id}
                  role="radio"
                  aria-checked={(cfg.bar_ball_style || "globe") === s.id}
                  onclick={() => { cfg!.bar_ball_style = s.id; save(); }}
                >
                  <span class="ball-prev"><Ball look={s.id} state="listening" level={0} size={48} /></span>
                  <span class="ball-name">{s.name}</span>
                </button>
              {/each}
            </div>
          </Row>
          <Row title="Bar position" desc="Or drag the bar anywhere on screen; Breakpoint remembers where you put it. Minimise it to a ball with the – button.">
            <Segmented
              bind:value={cfg.bar_position}
              options={cfg.bar_position === "custom"
                ? [{ value: "top", label: "Top" }, { value: "bottom", label: "Bottom" }, { value: "custom", label: "Where I put it" }]
                : [{ value: "top", label: "Top" }, { value: "bottom", label: "Bottom" }]}
              onchange={save}
            />
          </Row>
          <Row title="Caption colours" desc="You can also just ask: “make the captions yellow”.">
            <input class="field small2" bind:value={cfg.caption_background} oninput={save} />
            <input type="color" bind:value={cfg.caption_color} oninput={save} />
          </Row>
          <div class="preview">
            <div class="cap" style="background:{cfg.caption_background}; color:{cfg.caption_color}">This is how captions look on screen.</div>
          </div>
          <Row title="Show Breakpoint in screenshots" desc="Its windows are hidden from screen captures so the model never sees them. Turn on to record demos.">
            <Toggle bind:checked={cfg.show_in_capture} onchange={save} />
          </Row>
        </div>
      {:else if tab === "commands"}
        <header><h1>Commands</h1><p>These happen instantly, with no model. Anything else goes to the model.</p></header>
        <div class="card">
          {#each instant as [k, v]}
            <div class="cmd"><div class="ck">{k}</div><div class="cv">{v}</div></div>
          {/each}
        </div>
        <h3>Phone calls</h3>
        <div class="card">
          <p class="phone-intro">
            {#if isLinux}
              Say <b>“call Mom”</b> or <b>“dial 98765 43210”</b>. Breakpoint asks for your OK, then opens the number as a
              <code>tel:</code> link. Linux has no standard calling app, so this works only if an installed app (such as a
              softphone) handles <code>tel:</code> links.
            {:else}
              Say <b>“call Mom”</b> or <b>“dial 98765 43210”</b>. Breakpoint asks for your OK, then {phoneApp} places the call
              {isMac ? "through your iPhone (same Apple ID, Wi-Fi and Bluetooth on)" : "through your phone. Pair an Android phone or iPhone in Phone Link first"}.
              You talk through this {isMac ? "Mac" : "PC"}'s microphone and speakers.
            {/if}
          </p>
          <div class="mappings">
            <div class="local-head">
              <strong>Contacts{contactCount ? ` (${contactCount})` : ""}</strong>
              <span>One per line, like <code>Mom = +91 98765 43210</code>. A name that isn't here is looked up in {phoneApp} instead.</span>
            </div>
            <textarea class="field" rows="4" placeholder={"Mom = +91 98765 43210\nSam Carter = +44 20 7946 0958"} bind:value={cfg.phone_contacts} oninput={save}></textarea>
          </div>
          <div class="phone-actions">
            <label class="btn sm">
              Import contacts (.vcf)
              <input type="file" accept=".vcf,text/vcard,text/x-vcard" hidden onchange={importContacts} />
            </label>
            {#if !isLinux}
              <button class="btn sm" onclick={async () => { try { await api.openPhoneApp(); phoneMsg = ""; } catch (e) { phoneMsg = String(e); } }}>Open {phoneApp}</button>
            {/if}
            {#if phoneMsg}<span class="phone-msg">{phoneMsg}</span>{/if}
          </div>
          <p class="hint">Export contacts from your phone, Google Contacts or iCloud as a .vcf file to import them. They stay on this computer.</p>
        </div>
        <h3>Try asking</h3>
        <div class="card tries">
          {#each ["Open the Wi-Fi settings.", "Point to where I change the font size.", "Reply to this email saying I'll be there at 3.", "Summarise what I selected and paste it into a new note.", "Circle the cheapest flight on this page.", "Make the captions yellow with black text."] as t}
            <div class="try">“{t}”</div>
          {/each}
        </div>
      {:else if tab === "phone"}
        <header>
          <h1>Phone app</h1>
          <p>Control this {isMac ? "Mac" : "computer"} from the Breakpoint app on your Android phone or iPhone: say or type a request, watch each step and answer “Allow?” from the sofa.</p>
        </header>
        <div class="card">
          <Row title="Let my phone control this computer" desc="Runs a small encrypted server on your home network. Only phones you pair with the code below can connect.">
            <Toggle checked={cfg.remote_enabled} onchange={(v: boolean) => toggleRemote(v)} disabled={remoteBusy} />
          </Row>
        </div>
        {#if cfg.remote_enabled}
          <div class="card pair">
            {#if remote?.error}
              <p class="phone-msg">{remote.error}</p>
            {:else if remote?.qr}
              <div class="pair-grid">
                <div class="qr">{@html remote.qr}</div>
                <ol class="pair-steps">
                  <li>Install <b>Breakpoint</b> on your phone from the <a href="https://github.com/anuragstpl/breakpoint/releases" onclick={(e) => { e.preventDefault(); openUrl("https://github.com/anuragstpl/breakpoint/releases"); }}>releases page</a>.</li>
                  <li>Connect the phone to the same Wi-Fi as this {isMac ? "Mac" : "computer"}.</li>
                  <li>In the app, tap <b>My computer → Pair</b> and scan this code.</li>
                  {#if !isMac && !isLinux}<li>If Windows asks, allow Breakpoint on <b>private networks</b>.</li>{/if}
                </ol>
              </div>
              <div class="pair-meta">
                <span class="dot" class:live={remote.connected > 0}></span>
                {remote.connected > 0 ? `${remote.connected} phone${remote.connected > 1 ? "s" : ""} connected` : "No phone connected"}
                · {remote.name} · {remote.address}:{remote.port}
              </div>
              <div class="phone-actions">
                <button class="btn sm" onclick={copyRemote}>{remoteCopied ? "Copied" : "Copy pairing link"}</button>
                <button class="btn sm" onclick={resetRemote} disabled={remoteBusy}>Forget paired phones</button>
              </div>
              <p class="hint">The code works like a password: anyone who scans it can control this computer while they're on your network. “Forget paired phones” makes a new code and disconnects every phone. Traffic is encrypted and the phone checks it's talking to this computer.</p>
            {:else}
              <p class="hint">Preparing the pairing code…</p>
            {/if}
          </div>
        {/if}
      {:else if tab === "history"}
        <header class="row-h">
          <div><h1>History</h1><p>This session only. Nothing is written to disk.</p></div>
          <button class="btn sm" onclick={() => api.newChat()}>Clear and start over</button>
        </header>
        <div class="card">
          {#if !history.length}
            <p class="hint">Nothing yet. Press <kbd>{prettyHotkey(cfg.hotkey)}</kbd> or just speak.</p>
          {/if}
          {#each [...history].reverse() as h}
            <div class="hist">
              <div class="hq"><span class="badge">{h.source}</span> {h.request}</div>
              <div class="ha" class:bad={!h.ok}>{h.answer}</div>
              <div class="ht">{new Date(h.at).toLocaleTimeString()}</div>
            </div>
          {/each}
        </div>
      {:else if tab === "about"}
        <header><h1>About Breakpoint</h1><p>An open, any-model desktop agent for Windows and macOS, written in Rust.</p></header>
        <div class="card">
          <Row title="Version"><span class="mono">{st.version} · {st.platform}</span></Row>
          <Row title="Settings file" desc={st.config_path}><span></span></Row>
          <Row title="Privacy" desc="Screenshots go only to the model provider you choose, or nowhere with a local model. Audio goes only to the speech-to-text service you choose. Nothing is stored. API keys live in your OS keychain.">
            <span></span>
          </Row>
          <Row title="Safety" desc="Text on screen is treated as data, not instructions, but no defence against prompt injection is perfect. Keep an eye on it on untrusted sites, and keep reviews on for risky actions.">
            <span></span>
          </Row>
          {#if isMac}
            <Row title="macOS permissions" desc="Allow Breakpoint under System Settings → Privacy & Security → Screen Recording, Accessibility and Microphone, then restart it.">
              <button class="btn sm" onclick={() => openUrl("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")}>Open settings</button>
            </Row>
          {/if}
          <Row title="Quit" desc="Breakpoint keeps running in the tray until you quit.">
            <button class="btn sm danger" onclick={() => api.quit()}>Quit Breakpoint</button>
          </Row>
        </div>
      {/if}
    </main>
  </div>
{/if}

<style>
  .ball-grid {
    width: 100%;
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: 10px;
  }
  .ball-pick {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 14px 6px 10px;
    border-radius: 14px;
    border: 1px solid var(--line);
    background: var(--card);
    cursor: pointer;
    transition: border-color 0.15s, background 0.15s;
  }
  .ball-pick:hover {
    border-color: color-mix(in srgb, var(--accent) 50%, var(--line));
  }
  .ball-pick.on {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 10%, var(--card));
  }
  .ball-prev {
    width: 72px;
    height: 72px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: #0b0d12;
  }
  .ball-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text);
    text-align: center;
  }
  .app {
    display: grid;
    grid-template-columns: 230px 1fr;
    height: 100vh;
  }
  aside {
    background: var(--bg-2);
    border-right: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    padding: 18px 12px;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 8px 20px;
  }
  .brand img {
    width: 34px;
    height: 34px;
  }
  .bn {
    font-weight: 750;
    font-size: 16px;
    letter-spacing: -0.01em;
  }
  .bv {
    font-size: 11.5px;
    color: var(--text-3);
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  nav button {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 38px;
    padding: 0 12px;
    border-radius: 10px;
    font-weight: 550;
    color: var(--text-2);
    text-align: left;
    transition: background 0.15s, color 0.15s;
  }
  nav button:hover {
    background: var(--card-2);
    color: var(--text);
  }
  nav button.on {
    background: var(--card);
    color: var(--text);
    box-shadow: inset 0 0 0 1px var(--line-2);
  }
  nav svg {
    width: 18px;
    height: 18px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  nav button.on svg {
    stroke: var(--accent);
  }
  .foot {
    margin-top: auto;
    padding: 8px;
    font-size: 12px;
    color: var(--text-3);
  }
  .hk kbd {
    margin-left: 4px;
  }
  .save {
    margin-top: 8px;
    color: var(--ok);
    opacity: 0;
    transition: opacity 0.3s;
  }
  .save.show {
    opacity: 1;
  }
  .saveerr {
    margin-top: 8px;
    color: var(--bad);
  }

  main {
    overflow-y: auto;
    padding: 28px 36px 48px;
  }
  header {
    margin-bottom: 18px;
  }
  header h1 {
    margin: 0;
    font-size: 26px;
    letter-spacing: -0.02em;
  }
  header p {
    margin: 6px 0 0;
    color: var(--text-2);
  }
  .row-h {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
  }
  h3 {
    margin: 26px 0 10px;
    font-size: 13px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-3);
  }
  .card {
    background: var(--card);
    border: 1px solid var(--line);
    border-radius: var(--radius-lg);
    padding: 6px 22px;
  }
  .card textarea {
    margin: 14px 0;
  }
  .phone-intro { margin: 4px 0 6px; font-size: 13px; line-height: 1.55; color: var(--text-2); }
  .phone-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; padding: 4px 0; }
  .phone-msg { font-size: 12.5px; color: var(--text-2); }
  .pair { display: flex; flex-direction: column; gap: 12px; padding-top: 16px; padding-bottom: 14px; }
  .pair-grid { display: flex; gap: 20px; align-items: center; flex-wrap: wrap; }
  .qr { width: 196px; height: 196px; border-radius: 14px; overflow: hidden; background: #fff; padding: 6px; flex: none; box-shadow: 0 6px 24px rgba(0, 0, 0, 0.25); }
  .qr :global(svg) { width: 100%; height: 100%; display: block; }
  .pair-steps { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 8px; font-size: 13px; color: var(--text-2); flex: 1; min-width: 220px; }
  .pair-steps a { color: var(--accent); }
  .pair-meta { display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--text-2); }
  .pair-meta .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--text-3); }
  .pair-meta .dot.live { background: #22c55e; box-shadow: 0 0 8px #22c55e; }
  .mappings { display: flex; flex-direction: column; gap: 8px; padding: 12px 0 8px; }
  .mappings textarea { width: 100%; resize: vertical; font-family: var(--mono); font-size: 12px; min-height: 64px; }
  .local { padding: 12px 0 6px; border-bottom: 1px solid var(--line); margin-bottom: 4px; }
  .local-head { display: flex; flex-direction: column; gap: 2px; font-size: 13px; }
  .local-head span { color: var(--text-3); font-size: 12px; }
  .hint {
    color: var(--text-3);
    font-size: 12.5px;
    padding: 8px 0 12px;
    margin: 0;
  }
  .field.small {
    width: 110px;
  }
  .field.small2 {
    width: 260px;
  }
  input[type="range"] {
    width: 220px;
    accent-color: var(--accent);
  }
  input[type="color"] {
    width: 36px;
    height: 36px;
    border: 1px solid var(--line-2);
    border-radius: 10px;
    background: none;
    padding: 3px;
    cursor: pointer;
  }

  .hero {
    display: flex;
    align-items: center;
    gap: 24px;
    padding: 26px 28px;
    margin-bottom: 26px;
    border-radius: var(--radius-lg);
    background:
      radial-gradient(circle at 10% 0%, color-mix(in srgb, var(--accent) 35%, transparent), transparent 55%),
      radial-gradient(circle at 100% 100%, color-mix(in srgb, var(--accent-2) 30%, transparent), transparent 55%),
      var(--card);
    border: 1px solid var(--line-2);
  }
  .hero-text {
    flex: 1;
  }
  .hero h1 {
    margin: 0;
    font-size: 26px;
    line-height: 1.2;
    letter-spacing: -0.02em;
  }
  .hero h1 span {
    background: var(--grad);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }
  .hero p {
    color: var(--text-2);
    margin: 10px 0 0;
    max-width: 620px;
    line-height: 1.55;
  }

  .swatches {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .sw {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    border: 2px solid transparent;
    box-shadow: inset 0 0 0 2px rgba(0, 0, 0, 0.15);
  }
  .sw.on {
    border-color: var(--text);
  }
  .preview {
    padding: 18px;
    display: grid;
    place-items: center;
    border-radius: 14px;
    margin: 6px 0 12px;
    background: repeating-conic-gradient(var(--card-2) 0% 25%, var(--card) 0% 50%) 50% / 24px 24px;
  }
  .cap {
    padding: 12px 20px;
    border-radius: 14px;
    font-weight: 600;
    font-size: 16px;
  }

  .cmd {
    display: grid;
    grid-template-columns: 160px 1fr;
    gap: 16px;
    padding: 12px 0;
    border-bottom: 1px solid var(--line);
  }
  .cmd:last-child {
    border-bottom: 0;
  }
  .ck {
    font-weight: 650;
  }
  .cv {
    color: var(--text-2);
    line-height: 1.5;
  }
  .tries {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    padding: 16px;
  }
  .try {
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--card-2);
    color: var(--text-2);
  }

  .hist {
    padding: 12px 0;
    border-bottom: 1px solid var(--line);
  }
  .hist:last-child {
    border-bottom: 0;
  }
  .hq {
    font-weight: 600;
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .ha {
    color: var(--text-2);
    margin-top: 4px;
  }
  .ha.bad {
    color: var(--bad);
  }
  .ht {
    font-size: 11.5px;
    color: var(--text-3);
    margin-top: 4px;
  }
  .mono {
    font-family: var(--mono);
    font-size: 12.5px;
    color: var(--text-2);
  }
</style>
