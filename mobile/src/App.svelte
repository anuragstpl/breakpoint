<script lang="ts">
  import { onMount, tick } from "svelte";
  import Ball from "../../src/bar/Ball.svelte";
  import Settings from "./Settings.svelte";
  import { api, on, isAndroid, isIOS, type AppState } from "./lib/api";
  import { Recorder } from "./lib/recorder";

  type Item = { kind: "user" | "assistant" | "tool" | "answer" | "error" | "note"; text: string };
  type Side = {
    feed: Item[];
    running: boolean;
    status: string;
    partial: string;
    confirm: string | null;
    usd: number | null;
  };
  const blank = (): Side => ({ feed: [], running: false, status: "", partial: "", confirm: null, usd: null });

  let st = $state<AppState | null>(null);
  let phone = $state<Side>(blank());
  let pc = $state<Side>(blank());
  let pcLink = $state<"off" | "connecting" | "connected" | "disconnected">("off");
  let pcError = $state("");
  let pcMuted = $state(false);
  let text = $state("");
  let note = $state("");
  let recording = $state(false);
  let transcribing = $state(false);
  let level = $state(0);
  let showSettings = $state(false);
  let settingsSection = $state("");
  let feedEl = $state<HTMLDivElement | null>(null);
  const rec = new Recorder();
  rec.onLevel = (l) => (level = l);

  const target = $derived(st?.settings.target ?? "phone");
  const side = $derived(target === "computer" ? pc : phone);
  const pcName = $derived(st?.settings.pairing?.name ?? "");
  const ballState = $derived(
    side.confirm ? "review" : side.running ? "working" : recording ? "speaking" : target === "computer" && pcLink !== "connected" ? "off" : "listening",
  );
  const placeholder = $derived(
    target === "computer" ? (pcLink === "connected" ? `Tell ${pcName} what to do` : `Not connected to ${pcName}`) : "What should I do on this phone?",
  );

  async function load() {
    st = await api.state();
    if (st.settings.pairing) pcLink = st.remote_connected ? "connected" : "connecting";
  }

  function push(s: Side, kind: Item["kind"], t: string) {
    if (!t?.trim()) return;
    s.feed.push({ kind, text: t.trim() });
    if (s.feed.length > 200) s.feed.splice(0, s.feed.length - 200);
    scroll();
  }

  async function scroll() {
    await tick();
    feedEl?.scrollTo({ top: feedEl.scrollHeight, behavior: "smooth" });
  }

  // The same event kinds come from the phone's assistant and from the computer's bar.
  function apply(s: Side, kind: string, data: any) {
    switch (kind) {
      case "user":
        push(s, "user", typeof data === "string" ? data : data?.text);
        s.partial = "";
        break;
      case "running":
        s.running = !!data;
        if (data) s.usd = null;
        else {
          s.status = "";
          s.partial = "";
          s.confirm = null;
        }
        break;
      case "status":
        s.status = data;
        break;
      case "partial":
        s.partial = data;
        break;
      case "assistant":
        s.partial = "";
        push(s, "assistant", data);
        break;
      case "tool":
        push(s, "tool", data?.text ?? "");
        break;
      case "answer":
        s.partial = "";
        push(s, "answer", data);
        break;
      case "error":
        push(s, "error", data);
        break;
      case "usage":
        s.usd = typeof data?.usd === "number" ? data.usd : null;
        break;
      case "confirm":
        s.confirm = data?.text ?? "Allow this step?";
        note = "";
        break;
      case "confirm_done":
        s.confirm = null;
        break;
      case "muted":
        pcMuted = !!data;
        break;
    }
  }

  onMount(() => {
    load();
    const un = [
      on<{ kind: string; data: any }>("phone", (e) => apply(phone, e.kind, e.data)),
      on<any>("remote", (m) => {
        switch (m.type) {
          case "connecting":
            if (pcLink !== "connected") pcLink = "connecting";
            break;
          case "connected":
            pcLink = "connected";
            pcError = "";
            break;
          case "disconnected":
            pcLink = "disconnected";
            pcError = m.error ?? "";
            pc.running = false;
            pc.confirm = null;
            break;
          case "hello":
            pcMuted = !!m.muted;
            pc.running = !!m.running;
            pc.status = m.status ?? "";
            if (!pc.feed.length)
              for (const h of m.history ?? []) {
                push(pc, "user", h.request);
                push(pc, h.ok ? "answer" : "error", h.answer);
              }
            break;
          case "event":
            apply(pc, m.kind, m.data);
            break;
          case "transcribing":
            transcribing = !!m.on;
            break;
          case "heard":
            break;
          case "error":
            push(pc, "error", m.text);
            break;
        }
      }),
    ];
    // Back from Android's settings: the accessibility switch may have changed.
    const vis = () => document.visibilityState === "visible" && load();
    document.addEventListener("visibilitychange", vis);
    return () => {
      un.forEach((p) => p.then((f) => f()));
      document.removeEventListener("visibilitychange", vis);
    };
  });

  async function setTarget(t: "phone" | "computer") {
    if (!st) return;
    if (t === "computer" && !st.settings.pairing) {
      openSettings("computer");
      return;
    }
    st.settings.target = t;
    await api.save($state.snapshot(st.settings));
    if (t === "computer" && pcLink === "disconnected") api.reconnect();
  }

  function openSettings(section = "") {
    settingsSection = section;
    showSettings = true;
  }

  async function send(request = text) {
    const t = request.trim();
    if (!t) return;
    text = "";
    try {
      if (target === "computer") await api.remote({ type: "submit", text: t });
      else await api.run(t);
    } catch (e) {
      push(side, "error", String(e));
    }
  }

  async function stop() {
    if (target === "computer") api.remote({ type: "stop" }).catch(() => {});
    else api.stop();
  }

  async function decide(allow: boolean) {
    const n = note.trim() || undefined;
    if (target === "computer") await api.remote({ type: "decide", allow, note: n ?? "" }).catch(() => {});
    else await api.decide(allow, n);
    side.confirm = null;
    note = "";
  }

  async function toggleMic() {
    if (recording) {
      recording = false;
      const wav = await rec.stop();
      if (!wav) return;
      if (target === "computer") {
        try {
          await api.remote({ type: "audio", wav });
        } catch (e) {
          push(pc, "error", String(e));
        }
        return;
      }
      transcribing = true;
      try {
        const heard = await api.transcribe(wav);
        if (heard) await send(heard);
        else push(phone, "note", "I didn't catch that. Try again.");
      } catch (e) {
        push(phone, "error", String(e));
      } finally {
        transcribing = false;
      }
      return;
    }
    try {
      await rec.start();
      recording = true;
    } catch (e) {
      push(side, "error", "Breakpoint can't use the microphone. Allow it in the phone's settings, or use your keyboard's microphone.");
    }
  }

  function pcMute() {
    api.remote({ type: "mute", muted: !pcMuted }).catch(() => {});
  }

  const examples = $derived(
    target === "computer"
      ? ["Open YouTube and play lo-fi music", "Mute the volume", "Lock my screen in 10 minutes", "What's using the most memory?"]
      : st?.device.control
        ? ["Turn on Wi-Fi hotspot", "Send “on my way” to Mom on WhatsApp", "Set an alarm for 6:30", "Open Spotify and play my liked songs"]
        : isIOS
          ? ["Call Mom", "Text Sam that I'm running late", "Directions to the nearest pharmacy", "Run my “Good night” shortcut"]
          : ["Call +1 555 0100", "Text Sam that I'm running late", "Directions to the nearest pharmacy", "Search YouTube for cricket highlights"],
  );
</script>

<main>
  <header>
    <div class="brand">
      <span class="logo"></span>
      <span>Breakpoint</span>
    </div>
    <button class="icon" aria-label="Settings" onclick={() => openSettings()}>
      <svg viewBox="0 0 24 24"><path d="M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z" /><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" /></svg>
    </button>
  </header>

  <nav class="switch">
    <button class:on={target === "phone"} onclick={() => setTarget("phone")}>
      <svg viewBox="0 0 24 24"><rect x="6" y="2" width="12" height="20" rx="2.5" /><path d="M11 18h2" /></svg>
      This phone
    </button>
    <button class:on={target === "computer"} onclick={() => setTarget("computer")}>
      <svg viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="12" rx="2" /><path d="M8 20h8M12 16v4" /></svg>
      {pcName || "My computer"}
      {#if st?.settings.pairing}<span class="dot {pcLink}"></span>{/if}
    </button>
  </nav>

  <section class="stage" class:compact={side.feed.length > 0}>
    <div class="orb">
      <Ball look={st?.settings.ball ?? "globe"} state={ballState} level={recording ? level : 0} size={side.feed.length ? 64 : 150} />
    </div>
    {#if side.running}
      <p class="status">{side.status || "Working…"}</p>
    {:else if transcribing}
      <p class="status">Listening to what you said…</p>
    {:else if recording}
      <p class="status">Listening… tap the mic when you're done.</p>
    {:else if !side.feed.length}
      {#if target === "computer" && pcLink !== "connected"}
        <p class="lede">{pcLink === "connecting" ? `Connecting to ${pcName}…` : pcError || `Not connected to ${pcName}.`}</p>
        <button class="ghost" onclick={() => api.reconnect()}>Try again</button>
      {:else if target === "phone" && st && !st.providers.find((p) => p.id === st?.settings.provider)?.has_key && st.providers.find((p) => p.id === st?.settings.provider)?.needs_key}
        <p class="lede">Add a model's API key to let Breakpoint work on this phone, or pair your computer to control it from here.</p>
        <div class="row">
          <button class="primary" onclick={() => openSettings("model")}>Add an API key</button>
          <button class="ghost" onclick={() => openSettings("computer")}>Pair my computer</button>
        </div>
      {:else}
        <p class="lede">
          {target === "computer" ? `Say or type what ${pcName} should do.` : "Say or type what to do."}
          {#if target === "phone" && isAndroid && !st?.device.control}
            <br /><button class="link" onclick={() => openSettings("phone")}>Turn on screen control</button> to let Breakpoint tap and type in apps.
          {/if}
        </p>
        <div class="chips">
          {#each examples as ex}
            <button onclick={() => (text = ex)}>{ex}</button>
          {/each}
        </div>
      {/if}
    {/if}
  </section>

  {#if side.feed.length}
    <div class="feed" bind:this={feedEl}>
      {#each side.feed as item, i (i)}
        <div class="item {item.kind}">
          {#if item.kind === "tool"}
            <span class="tick"></span>
          {/if}
          <p>{item.text}</p>
        </div>
      {/each}
      {#if side.partial}
        <div class="item assistant live"><p>{side.partial}</p></div>
      {/if}
      {#if side.usd != null && !side.running && side.usd > 0}
        <div class="cost">This task cost ${side.usd < 0.01 ? side.usd.toFixed(4) : side.usd.toFixed(3)}</div>
      {/if}
    </div>
  {:else}
    <div class="spacer"></div>
  {/if}

  {#if side.confirm}
    <div class="confirm">
      <p class="q">{side.confirm}</p>
      <input placeholder="Or tell it what to do instead…" bind:value={note} />
      <div class="row">
        <button class="deny" onclick={() => decide(false)}>{note.trim() ? "Send note" : "Don't"}</button>
        <button class="allow" onclick={() => decide(true)}>Allow</button>
      </div>
    </div>
  {/if}

  <footer>
    {#if target === "computer" && pcLink === "connected"}
      <button class="icon small" class:muted={pcMuted} aria-label={pcMuted ? "Unmute the computer's microphone" : "Mute the computer's microphone"} onclick={pcMute}>
        {#if pcMuted}
          <svg viewBox="0 0 24 24"><path d="M3 3l18 18M9 9v2a3 3 0 0 0 5.1 2.1M15 9.3V5a3 3 0 0 0-5.7-1.3M19 11a7 7 0 0 1-1.1 3.8M5 11a7 7 0 0 0 11.6 5.3M12 18v3" /></svg>
        {:else}
          <svg viewBox="0 0 24 24"><path d="M12 2a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V5a3 3 0 0 1 3-3zM5 11a7 7 0 0 0 14 0M12 18v3" /></svg>
        {/if}
      </button>
    {/if}
    <div class="composer">
      <textarea
        rows="1"
        {placeholder}
        bind:value={text}
        disabled={target === "computer" && pcLink !== "connected"}
        onkeydown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            send();
          }
        }}
      ></textarea>
      {#if side.running}
        <button class="send stop" aria-label="Stop" onclick={stop}><span></span></button>
      {:else if text.trim()}
        <button class="send" aria-label="Send" onclick={() => send()}>
          <svg viewBox="0 0 24 24"><path d="M5 12h14M13 6l6 6-6 6" /></svg>
        </button>
      {:else}
        <button class="send mic" class:rec={recording} aria-label={recording ? "Stop listening" : "Speak"} onclick={toggleMic} disabled={transcribing || (target === "computer" && pcLink !== "connected")}>
          <svg viewBox="0 0 24 24"><path d="M12 2a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V5a3 3 0 0 1 3-3zM5 11a7 7 0 0 0 14 0M12 18v3" /></svg>
        </button>
      {/if}
    </div>
  </footer>
</main>

{#if showSettings && st}
  <Settings bind:st section={settingsSection} onclose={() => { showSettings = false; load(); }} />
{/if}
