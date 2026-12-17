<script lang="ts">
  import { onMount, tick } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api, onAgent, on, applyTheme, prettyHotkey, type Config, type HistoryItem } from "../lib/ipc";
  import Orb from "./Orb.svelte";
  import Ball from "./Ball.svelte";

  type Item = { id: number; kind: "user" | "assistant" | "tool" | "answer" | "error" | "steer" | "info"; text: string; tool?: string; cost?: string; costTip?: string };
  /** Tokens and cost of the current (or last) task, from the agent. */
  type Usage = { input: number; output: number; cached: number; requests: number; usd: number | null; billing: "metered" | "local" | "plan" | null };

  let expanded = $state(false);
  let input = $state("");
  let feed = $state<Item[]>([]);
  let running = $state(false);
  let status = $state("");
  let step = $state(0);
  let partial = $state("");
  let confirm = $state<{ text: string } | null>(null);
  let note = $state("");
  let muted = $state(false);
  let level = $state(0);
  let speaking = $state(false);
  let transcribing = $state(false);
  let voiceState = $state("starting");
  let heard = $state("");
  let heardAt = $state(0);
  let selection = $state("");
  let cfg = $state<Config | null>(null);
  let focused = $state(false);
  let lastActivity = $state(Date.now());
  let now = $state(Date.now());
  // Compact mode: the pill takes typing in place instead of unfolding.
  let typing = $state(false);
  let minimized = $state(false);
  // Folded into the ball, but opened to ask for an OK: fold back after.
  let refoldAfterReview = false;
  let lastLine = $state("");
  // A request heard without the wake word: show how to start it instead of the old answer.
  let ignoredWake = $state("");
  let ignoredAt = $state(0);
  let usage = $state<Usage | null>(null);
  const compact = $derived(!!cfg?.bar_compact);

  let shell: HTMLDivElement;
  let inputEl: HTMLInputElement | undefined = $state();
  let feedEl: HTMLDivElement | undefined = $state();
  let nextId = 1;

  const win = getCurrentWindow();

  /** "0.4¢", "12¢", "$1.23"; tokens when the price isn't known; "Free" on this computer. */
  function costLabel(u: Usage | null): string {
    if (!u || !u.requests || u.billing === "plan") return "";
    if (u.billing === "local") return "Free";
    if (u.usd == null) {
      const n = u.input + u.cached + u.output;
      return n >= 1000 ? `${(n / 1000).toFixed(n >= 100000 ? 0 : 1)}k tokens` : `${n} tokens`;
    }
    const c = u.usd * 100;
    if (c >= 100) return `$${u.usd.toFixed(2)}`;
    if (c >= 10) return `${c.toFixed(0)}¢`;
    if (c >= 0.1) return `${c.toFixed(1)}¢`;
    return c > 0 ? "<0.1¢" : "0¢";
  }
  function costTip(u: Usage | null): string {
    if (!u || !u.requests) return "";
    const k = (n: number) => (n >= 1000 ? `${(n / 1000).toFixed(1)}k` : `${n}`);
    const what = u.usd == null && u.billing === "metered" ? " (price not known for this model)" : "";
    return `This task: ${k(u.input)} input + ${k(u.cached)} cached + ${k(u.output)} output tokens, ${u.requests} request${u.requests === 1 ? "" : "s"}${what}`;
  }
  const taskCost = $derived(costLabel(usage));
  // The tool the agent used last in this task, for ball styles that show what it is doing.
  const lastTool = $derived(running ? ([...feed].reverse().find((i) => i.kind === "tool")?.tool ?? "") : "");

  function push(kind: Item["kind"], text: string, tool?: string) {
    feed = [...feed.slice(-40), { id: nextId++, kind, text, tool }];
    lastActivity = Date.now();
    tick().then(() => feedEl?.scrollTo({ top: feedEl.scrollHeight, behavior: "smooth" }));
  }

  const hint = $derived.by(() => {
    if (!cfg) return "";
    const hk = prettyHotkey(cfg.hotkey);
    if (muted || !cfg.voice_enabled) return `Press ${hk} or click to type`;
    if (cfg.voice_mode === "push") return `Press ${hk} and speak`;
    if (cfg.wake_word) return `Say “${cfg.wake_phrase}, …” or press ${hk}`;
    return `Just say what you want · ${hk}`;
  });

  const orbState = $derived(
    confirm ? "review" : running ? "working" : transcribing ? "thinking" : muted || voiceState === "muted" ? "muted" : voiceState === "no-mic" ? "off" : speaking ? "speaking" : "listening",
  );

  // When speech was last heard: the pill stays open a moment after you stop.
  let speechAt = $state(0);
  const micLive = $derived(!muted && voiceState !== "muted" && voiceState !== "no-mic" && !!cfg?.voice_enabled);
  // A muted mic sends no more levels, so the last one ("speaking") would stick: clear it.
  $effect(() => {
    if (!micLive) {
      speaking = false;
      level = 0;
      speechAt = 0;
    }
  });

  const pillText = $derived.by(() => {
    if (confirm) return "Waiting for your OK";
    if (running) {
      const live = partial ? partial.split("\n").filter((l) => l.trim()).pop() : "";
      return live || lastLine || status || "Working…";
    }
    if (transcribing) return "Got it…";
    if (micLive && (speaking || now - speechAt < 1500)) return "Listening…";
    if (ignoredWake && now - ignoredAt < 5000) return `Say “${ignoredWake}, …” first`;
    if (heard && now - heardAt < 4000) return `“${heard}”`;
    if (voiceState === "no-mic" && !muted) return "No microphone — click to type";
    const last = feed[feed.length - 1];
    // In compact mode the pill is the only place answers show, so they stay up longer.
    if (last && (last.kind === "answer" || last.kind === "error") && now - lastActivity < (compact ? 30000 : 10000)) return last.text;
    return hint;
  });

  // Idle: fold into the ball by itself. Anything to show (speech, work, an answer, typing) opens the pill.
  const idleBall = $derived(
    !!cfg?.bar_auto_ball && !minimized && !expanded && !typing && !running && !confirm && !transcribing && pillText === hint,
  );
  const ballShown = $derived(minimized || idleBall);
  $effect(() => {
    ballShown;
    tick().then(fit);
  });

  // The pill shows the cost while the task runs and beside its answer.
  const pillCost = $derived.by(() => {
    if (!taskCost || confirm) return "";
    if (running) return taskCost;
    const last = feed[feed.length - 1];
    return last && (last.kind === "answer" || last.kind === "error") && pillText === last.text ? taskCost : "";
  });

  async function fit() {
    if (!shell) return;
    const r = shell.getBoundingClientRect();
    await api.barFit(Math.ceil(r.width) + 36, Math.ceil(r.height) + 36);
  }

  /** Click-or-drag: a press that moves drags the window; one that doesn't is a click. */
  function dragOrClick(node: HTMLElement, onClick: () => void) {
    let start: { x: number; y: number } | null = null;
    let dragging = false;
    const down = (e: PointerEvent) => {
      if (e.button !== 0 || (e.target as HTMLElement).closest("button, input")) return;
      start = { x: e.screenX, y: e.screenY };
      dragging = false;
      node.setPointerCapture(e.pointerId);
    };
    const move = (e: PointerEvent) => {
      if (!start || dragging) return;
      const d = Math.hypot(e.screenX - start.x, e.screenY - start.y);
      if (d > 4) {
        dragging = true;
        if (node.hasPointerCapture(e.pointerId)) node.releasePointerCapture(e.pointerId);
        win.startDragging().catch(() => {});
      }
    };
    const up = (e: PointerEvent) => {
      if (start && !dragging && !(e.target as HTMLElement).closest("button, input")) onClick();
      start = null;
    };
    node.addEventListener("pointerdown", down);
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", up);
    return {
      update(fn: () => void) {
        onClick = fn;
      },
      destroy() {
        node.removeEventListener("pointerdown", down);
        node.removeEventListener("pointermove", move);
        node.removeEventListener("pointerup", up);
      },
    };
  }

  async function minimize() {
    minimized = true;
    expanded = false;
    typing = false;
    input = "";
    await api.setBarMinimized(true);
    await tick();
    await fit();
  }

  async function restore(openInput = false) {
    minimized = false;
    await api.setBarMinimized(false);
    await tick();
    await fit();
    if (openInput) expand(true);
  }

  async function expand(focusInput = true) {
    lastActivity = Date.now(); // opening counts as activity, or the idle fold closes it at once
    if (minimized) {
      minimized = false;
      api.setBarMinimized(false);
    }
    if (compact && !confirm) {
      // Compact: type right in the pill.
      if (!focusInput) return;
      typing = true;
      await tick();
      await fit();
      await win.setFocus().catch(() => {});
      inputEl?.focus();
      // Activating the window can move focus once more; take it back.
      setTimeout(() => inputEl?.focus(), 80);
      return;
    }
    expanded = true;
    await tick();
    await fit();
    if (focusInput) {
      await win.setFocus().catch(() => {});
      inputEl?.focus();
    }
  }

  async function collapse() {
    expanded = false;
    typing = false;
    input = "";
    await tick();
    await fit();
  }

  async function send() {
    const text = input.trim();
    if (!text) return;
    input = "";
    if (!running) push("user", text);
    if (typing) {
      typing = false;
      inputEl?.blur();
      tick().then(fit);
    }
    await api.submit(text);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      send();
    } else if (e.key === "Escape") {
      if (typing && !running) {
        typing = false;
        input = "";
        tick().then(fit);
        api.hideBar();
      } else if (running) api.stop();
      else if (input) input = "";
      else {
        api.hideBar();
        collapse();
      }
    }
  }

  async function decide(allow: boolean) {
    await api.decide(allow, allow ? undefined : note.trim() || undefined);
    confirm = null;
    note = "";
    afterReview();
  }

  async function afterReview() {
    if (refoldAfterReview) {
      refoldAfterReview = false;
      expanded = false;
      minimized = true;
      await tick();
      await fit();
    } else if (compact && expanded) {
      collapse();
    }
  }

  function itemIcon(k: Item["kind"]) {
    return { user: "›", assistant: "✦", tool: "•", answer: "✓", error: "!", steer: "↪", info: "i" }[k];
  }

  onMount(() => {
    const unl: Promise<() => void>[] = [];
    api.state().then((s) => {
      cfg = s.config;
      minimized = s.config.bar_minimized;
      muted = s.muted;
      running = s.running;
      voiceState = s.listening ? "listening" : s.muted ? "muted" : "starting";
      applyTheme(s.config);
      for (const h of s.history.slice(-6) as HistoryItem[]) {
        push("user", h.request);
        push(h.ok ? "answer" : "error", h.answer);
      }
      fit();
    });

    unl.push(
      onAgent(({ kind, data }) => {
        switch (kind) {
          case "user":
            if (data.source !== "typed") push("user", data.text);
            partial = "";
            step = 0;
            break;
          case "heard":
            heard = data;
            heardAt = lastActivity = Date.now();
            ignoredWake = "";
            break;
          case "ignored":
            ignoredWake = data;
            ignoredAt = Date.now();
            // The old answer has had its turn: don't bring it back once the hint fades.
            lastActivity = 0;
            break;
          case "running":
            running = data;
            if (data) {
              usage = null;
              partial = "";
              lastLine = "";
              if (!expanded && !compact && !minimized) expand(false);
            } else {
              status = "";
              step = 0;
              confirm = null;
              lastLine = "";
            }
            break;
          case "status":
            status = data;
            break;
          case "step":
            step = data;
            partial = "";
            break;
          case "partial":
            partial = data;
            break;
          case "assistant":
            lastLine = data;
            push("assistant", data);
            partial = "";
            break;
          case "tool":
            lastLine = data.text;
            push("tool", data.text, data.name);
            break;
          case "answer":
            partial = "";
            push("answer", data);
            if (taskCost) feed[feed.length - 1] = { ...feed[feed.length - 1], cost: taskCost, costTip: costTip(usage) };
            break;
          case "usage":
            usage = data;
            break;
          case "error":
            push("error", data);
            break;
          case "steer":
            push("steer", data);
            break;
          case "confirm":
            confirm = { text: data.text };
            note = "";
            // Always unfold to ask: the user has to see what they are allowing.
            if (minimized) {
              refoldAfterReview = true;
              minimized = false;
            }
            typing = false;
            if (!expanded) expand(false);
            else tick().then(fit);
            break;
          case "confirm_done":
            confirm = null;
            afterReview();
            break;
          case "muted":
            muted = data;
            break;
          case "voice":
            voiceState = data;
            break;
          case "transcribing":
            transcribing = data;
            break;
          case "selection":
            selection = data;
            break;
          case "summoned":
            break;
        }
      }),
    );
    unl.push(
      on<{ level: number; speaking: boolean }>("level", (p) => {
        if (!micLive) return;
        level = p.level;
        speaking = p.speaking;
        if (p.speaking) speechAt = Date.now();
      }),
    );
    unl.push(on<boolean>("expand", (focus) => expand(focus)));
    unl.push(on("collapse", () => collapse()));
    unl.push(on("refit", () => fit()));
    unl.push(on("blur-input", () => inputEl?.blur()));
    unl.push(
      on<Config>("config", (c) => {
        cfg = c;
        if (c.bar_minimized !== minimized) {
          minimized = c.bar_minimized;
          if (minimized) {
            expanded = false;
            typing = false;
          }
          tick().then(fit);
        }
        if (c.bar_compact && expanded && !confirm && !running) collapse();
        applyTheme(c);
        fit();
      }),
    );
    unl.push(on<HistoryItem[]>("history", (h) => h.length === 0 && (feed = [])));
    win.onFocusChanged(({ payload }) => (focused = payload)).then((u) => unl.push(Promise.resolve(u)));

    const ro = new ResizeObserver(() => fit());
    ro.observe(shell);

    // Fold back into the pill when idle.
    const timer = setInterval(() => {
      now = Date.now();
      if ((expanded || typing) && !running && !confirm && !focused && !input && now - lastActivity > 12000) collapse();
    }, 1000);

    return () => {
      ro.disconnect();
      clearInterval(timer);
      unl.forEach((p) => p.then((u) => u()));
    };
  });
</script>

<div class="stage">
  <div class="shell" class:expanded class:running class:review={!!confirm} class:ballmode={ballShown} bind:this={shell}>
    {#if ballShown}
      <div
        class="ball-hit"
        role="button"
        tabindex="0"
        title={minimized ? `${pillText} — click to open, drag to move` : `${pillText} — click to type, drag to move`}
        use:dragOrClick={() => (minimized ? restore() : expand(true))}
        onkeydown={(e) => (e.key === "Enter" || e.key === " ") && (minimized ? restore() : expand(true))}
      >
        <Ball look={cfg?.bar_ball_style ?? "globe"} state={orbState} {level} {step} action={lastTool} />
      </div>
    {:else if !expanded}
      <div class="pill" class:typing role="presentation" use:dragOrClick={() => expand(true)} title={typing ? "" : pillText}>
        <Orb state={orbState} {level} size={30} />
        {#if typing}
          <input
            bind:this={inputEl}
            bind:value={input}
            onkeydown={onKey}
            onblur={() => setTimeout(() => {
              if (typing && !input.trim() && document.activeElement !== inputEl) {
                typing = false;
                tick().then(fit);
              }
            }, 300)}
            class="pill-input"
            placeholder={running ? "Tell it what to change…" : "Ask Breakpoint to do anything…"}
            spellcheck="false"
            autocomplete="off"
          />
        {:else}
          <span class="pill-text" class:dim={!running && pillText === hint}>{pillText}</span>
          {#if pillCost}<span class="pill-cost" title={costTip(usage)}>{pillCost}</span>{/if}
        {/if}
        {#if running}
          <button class="stop-mini" title="Stop (Esc Esc)" onclick={(e) => { e.stopPropagation(); api.stop(); }}>
            <span></span>
          </button>
        {/if}
        <button
          class="icon"
          class:off={muted}
          title={muted ? "Turn the microphone on" : "Turn the microphone off"}
          onclick={(e) => { e.stopPropagation(); api.toggleMic().then((m) => (muted = m)); }}
        >
          {#if muted}
            <svg viewBox="0 0 24 24"><path d="M3 3l18 18M9 9v3a3 3 0 0 0 5 2.2M15 10V5a3 3 0 0 0-5.9-.8M19 11a7 7 0 0 1-1.2 3.9M5 11a7 7 0 0 0 11.3 5.5M12 18v3" /></svg>
          {:else}
            <svg viewBox="0 0 24 24"><rect x="9" y="2" width="6" height="12" rx="3" /><path d="M5 11a7 7 0 0 0 14 0M12 18v3" /></svg>
          {/if}
        </button>
        <button class="icon" title="Settings" onclick={(e) => { e.stopPropagation(); api.openSettings(); }}>
          <svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="3" /><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" /></svg>
        </button>
        <button class="icon" title="Minimise to a ball" onclick={(e) => { e.stopPropagation(); minimize(); }}>
          <svg viewBox="0 0 24 24"><path d="M6 12h12" /></svg>
        </button>
      </div>
    {:else}
      <div class="head" data-tauri-drag-region>
        <Orb state={orbState} {level} size={34} />
        <input
          bind:this={inputEl}
          bind:value={input}
          onkeydown={onKey}
          class="ask"
          placeholder={running ? "Tell it what to change…" : "Ask Breakpoint to do anything…"}
          spellcheck="false"
          autocomplete="off"
        />
        {#if input}
          <button class="send" onclick={send} title="Send (Enter)">
            <svg viewBox="0 0 24 24"><path d="M5 12h14M13 6l6 6-6 6" /></svg>
          </button>
        {/if}
        <button class="icon" title={muted ? "Microphone off" : "Microphone on"} class:off={muted} onclick={() => api.toggleMic().then((m) => (muted = m))}>
          {#if muted}
            <svg viewBox="0 0 24 24"><path d="M3 3l18 18M9 9v3a3 3 0 0 0 5 2.2M15 10V5a3 3 0 0 0-5.9-.8M19 11a7 7 0 0 1-1.2 3.9M5 11a7 7 0 0 0 11.3 5.5M12 18v3" /></svg>
          {:else}
            <svg viewBox="0 0 24 24"><rect x="9" y="2" width="6" height="12" rx="3" /><path d="M5 11a7 7 0 0 0 14 0M12 18v3" /></svg>
          {/if}
        </button>
        <button class="icon" title="New conversation" onclick={() => { api.newChat(); feed = []; }}>
          <svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14" /></svg>
        </button>
        <button class="icon" title="Settings" onclick={() => api.openSettings()}>
          <svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="3" /><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" /></svg>
        </button>
        <button class="icon" title="Minimise to a ball" onclick={() => minimize()}>
          <svg viewBox="0 0 24 24"><path d="M6 12h12" /></svg>
        </button>
        <button class="icon" title="Fold away (Esc)" onclick={() => { api.hideBar(); collapse(); }}>
          <svg viewBox="0 0 24 24"><path d="M6 15l6-6 6 6" /></svg>
        </button>
      </div>

      {#if selection && !running}
        <div class="selection">Using your selection: “{selection}”</div>
      {/if}

      {#if feed.length || partial}
        <div class="feed" bind:this={feedEl}>
          {#each feed as item (item.id)}
            <div class="item {item.kind}">
              <span class="ic">{itemIcon(item.kind)}</span>
              <span class="tx">{item.text}{#if item.cost}<span class="cost-tag" title={item.costTip}>{item.cost}</span>{/if}</span>
            </div>
          {/each}
          {#if partial && running}
            <div class="item assistant live"><span class="ic">✦</span><span class="tx">{partial}</span></div>
          {/if}
        </div>
      {:else}
        <div class="empty">
          <div class="chips">
            {#each ["Open my downloads", "Point to where I change the font size", "Summarise this page into a new note", "Turn on dark mode"] as s}
              <button class="chip" onclick={() => { input = s; inputEl?.focus(); }}>{s}</button>
            {/each}
          </div>
          <div class="tip">{hint} · Esc twice stops · move the mouse to take over</div>
        </div>
      {/if}

      {#if confirm}
        <div class="review-card">
          <div class="rv-title">
            <span class="shield">
              <svg viewBox="0 0 24 24"><path d="M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6z" /></svg>
            </span>
            Allow this step?
          </div>
          <div class="rv-text">{confirm.text}</div>
          <input class="field rv-note" placeholder="Or tell it what to do instead…" bind:value={note} onkeydown={(e) => e.key === "Enter" && decide(false)} />
          <div class="rv-actions">
            <span class="rv-hint">Say “yes” or “no”</span>
            <button class="btn sm" onclick={() => decide(false)}>{note.trim() ? "Do this instead" : "Deny"}</button>
            <button class="btn sm primary" onclick={() => decide(true)}>Allow</button>
          </div>
        </div>
      {/if}

      {#if running}
        <div class="status">
          <span class="spinner"></span>
          <span class="st">{status || "Working…"}</span>
          {#if step}<span class="badge">Step {step}</span>{/if}
          {#if taskCost}<span class="badge" title={costTip(usage)}>{taskCost}</span>{/if}
          <button class="btn sm danger" onclick={() => api.stop()}>Stop <kbd>Esc Esc</kbd></button>
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .stage {
    padding: 18px;
    width: max-content;
    margin: 0 auto;
  }
  .shell {
    background: var(--glass);
    backdrop-filter: blur(24px) saturate(1.4);
    -webkit-backdrop-filter: blur(24px) saturate(1.4);
    border: 1px solid var(--line-2);
    border-radius: 999px;
    width: max-content;
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.28), 0 1px 3px rgba(0, 0, 0, 0.2);
    transition: border-radius 0.25s var(--ease), border-color 0.3s;
    overflow: hidden;
    position: relative;
  }
  .shell::before {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    padding: 1px;
    background: var(--grad);
    -webkit-mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0);
    -webkit-mask-composite: xor;
    mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0);
    mask-composite: exclude;
    opacity: 0;
    transition: opacity 0.3s;
    pointer-events: none;
  }
  .shell.running::before,
  .shell.review::before {
    opacity: 1;
  }
  .shell.ballmode {
    background: transparent;
    backdrop-filter: none;
    -webkit-backdrop-filter: none;
    border-color: transparent;
    box-shadow: none;
    overflow: visible;
    border-radius: 50%;
  }
  .shell.ballmode::before {
    display: none;
  }
  .ball-hit {
    padding: 8px;
    cursor: grab;
    border-radius: 50%;
    outline: none;
  }
  .ball-hit:active {
    cursor: grabbing;
  }
  /* Presses on the text or orb go to the pill itself, which is the drag region. */
  .pill > :global(:not(button):not(input)),
  .ball-hit > :global(*) {
    pointer-events: none;
  }
  .pill.typing {
    cursor: text;
  }
  .pill-input {
    width: 380px;
    background: transparent;
    border: 0;
    outline: none;
    color: var(--text);
    font: inherit;
    font-size: 13.5px;
  }
  .pill-input::placeholder {
    color: var(--text-3);
  }
  .shell.expanded {
    width: 600px;
    border-radius: var(--radius-lg);
  }

  .pill {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 46px;
    padding: 0 8px 0 8px;
    max-width: 540px;
    cursor: pointer;
  }
  .pill-text {
    font-size: 13.5px;
    font-weight: 550;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    padding-right: 4px;
    max-width: 380px;
  }
  /* The pill's own controls (mic, settings, minimise): a tight group at its end. */
  .pill .icon {
    width: 28px;
    height: 28px;
    border-radius: 8px;
  }
  .pill .icon + .icon {
    margin-left: -7px;
  }
  .pill .icon svg {
    width: 16px;
    height: 16px;
  }
  .pill-cost {
    flex: none;
    font-size: 11.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--text-2);
    background: var(--card-2);
    border-radius: 999px;
    padding: 2px 8px;
    margin-left: -4px;
  }
  .cost-tag {
    margin-left: 8px;
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--text-3);
    white-space: nowrap;
  }
  .pill-text.dim {
    color: var(--text-2);
    font-weight: 500;
  }

  .icon {
    width: 32px;
    height: 32px;
    flex: none;
    border-radius: 10px;
    display: grid;
    place-items: center;
    color: var(--text-2);
    transition: background 0.15s, color 0.15s;
  }
  .icon:hover {
    background: var(--card-2);
    color: var(--text);
  }
  .icon.off {
    color: var(--bad);
  }
  .icon svg,
  .send svg {
    width: 18px;
    height: 18px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .stop-mini {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--bad) 22%, transparent);
    flex: none;
  }
  .stop-mini span {
    width: 10px;
    height: 10px;
    border-radius: 2px;
    background: var(--bad);
  }

  .head {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 10px 10px 12px;
  }
  .ask {
    flex: 1;
    min-width: 0;
    height: 40px;
    background: transparent;
    border: 0;
    outline: none;
    font-size: 16px;
    padding: 0 8px;
  }
  .ask::placeholder {
    color: var(--text-3);
  }
  .send {
    width: 34px;
    height: 34px;
    border-radius: 10px;
    background: var(--grad);
    color: #fff;
    display: grid;
    place-items: center;
    flex: none;
  }

  .selection {
    margin: 0 16px 8px;
    font-size: 12px;
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .feed {
    border-top: 1px solid var(--line);
    max-height: 300px;
    overflow-y: auto;
    padding: 10px 14px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .item {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    font-size: 13.5px;
    line-height: 1.45;
    animation: fade-up 0.25s var(--ease);
    user-select: text;
  }
  .item .ic {
    width: 18px;
    flex: none;
    text-align: center;
    color: var(--text-3);
    font-weight: 700;
  }
  .item.user .tx {
    font-weight: 600;
  }
  .item.user .ic {
    color: var(--accent);
  }
  .item.tool {
    font-size: 12.5px;
    color: var(--text-2);
  }
  .item.tool .tx {
    font-family: var(--mono);
    font-size: 12px;
  }
  .item.answer .ic {
    color: var(--ok);
  }
  .item.error {
    color: color-mix(in srgb, var(--bad) 80%, var(--text));
  }
  .item.error .ic {
    color: var(--bad);
  }
  .item.steer .ic {
    color: var(--accent-3);
  }
  .item.assistant .ic {
    color: var(--accent-2);
  }
  .item.live .tx::after {
    content: "▍";
    animation: blink 1s steps(2) infinite;
    color: var(--accent);
  }
  @keyframes blink {
    50% {
      opacity: 0;
    }
  }

  .empty {
    border-top: 1px solid var(--line);
    padding: 12px 14px 14px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    font-size: 12.5px;
    padding: 6px 11px;
    border-radius: 999px;
    background: var(--card-2);
    border: 1px solid var(--line);
    color: var(--text-2);
    transition: border-color 0.2s, color 0.2s;
  }
  .chip:hover {
    border-color: var(--accent);
    color: var(--text);
  }
  .tip {
    margin-top: 10px;
    font-size: 11.5px;
    color: var(--text-3);
  }

  .review-card {
    margin: 4px 12px 12px;
    padding: 12px 14px;
    border-radius: 14px;
    background: color-mix(in srgb, var(--warn) 9%, var(--card));
    border: 1px solid color-mix(in srgb, var(--warn) 45%, transparent);
    animation: fade-up 0.25s var(--ease);
  }
  .rv-title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 700;
    font-size: 13.5px;
  }
  .shield svg {
    width: 16px;
    height: 16px;
    fill: var(--warn);
  }
  .rv-text {
    margin: 6px 0 10px;
    font-size: 13.5px;
    color: var(--text);
    user-select: text;
  }
  .rv-note {
    height: 34px;
    font-size: 13px;
  }
  .rv-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 10px;
  }
  .rv-hint {
    flex: 1;
    font-size: 12px;
    color: var(--text-3);
  }

  .status {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px 12px 16px;
    border-top: 1px solid var(--line);
  }
  .st {
    flex: 1;
    font-size: 13px;
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .status kbd {
    font-size: 10.5px;
    padding: 0 5px;
  }
  .spinner {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 2px solid var(--line-2);
    border-top-color: var(--accent);
    animation: spin 0.8s linear infinite;
    flex: none;
  }
</style>
