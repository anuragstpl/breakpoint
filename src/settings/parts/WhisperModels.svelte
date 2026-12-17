<script lang="ts">
  import { onMount } from "svelte";
  import { api, on, type SttModel } from "../../lib/ipc";

  let { models = $bindable([]), selected = $bindable(""), onchange }: {
    models: SttModel[];
    selected: string;
    onchange: () => void;
  } = $props();

  let progress = $state<Record<string, number>>({});
  let error = $state("");

  const refresh = async () => (models = await api.sttModels());

  onMount(() => {
    refresh();
    const u = on<{ id: string; done: number; total: number }>("stt-download", (p) => {
      progress[p.id] = p.total ? p.done / p.total : 0;
    });
    return () => u.then((f) => f());
  });

  async function download(id: string) {
    error = "";
    progress[id] = 0;
    try {
      await api.sttDownload(id);
      await refresh();
      choose(id);
    } catch (e) {
      error = String(e);
    } finally {
      delete progress[id];
    }
  }

  async function remove(id: string) {
    error = "";
    try {
      await api.sttRemove(id);
      await refresh();
    } catch (e) {
      error = String(e);
    }
  }

  function choose(id: string) {
    selected = id;
    onchange();
  }
</script>

<div class="models">
  {#each models as m (m.id)}
    {@const busy = progress[m.id] !== undefined}
    <div class="model" class:on={m.downloaded && selected === m.id}>
      <button class="pick" disabled={!m.downloaded} onclick={() => choose(m.id)} aria-label={`Use ${m.label}`}>
        <span class="dot" class:ready={m.downloaded}></span>
        <span class="text">
          <span class="name">{m.label} <span class="size">{m.size_mb} MB</span></span>
          <span class="note">{m.note}</span>
        </span>
      </button>
      {#if busy}
        <div class="bar" title="Downloading"><div style={`width:${Math.round((progress[m.id] ?? 0) * 100)}%`}></div></div>
        <span class="pct">{Math.round((progress[m.id] ?? 0) * 100)}%</span>
      {:else if m.downloaded}
        {#if selected === m.id}<span class="badge ok">In use</span>{/if}
        <button class="btn sm ghost" onclick={() => remove(m.id)}>Remove</button>
      {:else}
        <button class="btn sm" onclick={() => download(m.id)}>Download</button>
      {/if}
    </div>
  {/each}
  {#if error}<p class="err">{error}</p>{/if}
</div>

<style>
  .models { display: flex; flex-direction: column; gap: 6px; padding: 6px 0 4px; }
  .model {
    display: flex; align-items: center; gap: 10px; padding: 8px 10px;
    border: 1px solid var(--line); border-radius: 10px; background: var(--card-2);
  }
  .model.on { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent) inset; }
  .pick {
    flex: 1; display: flex; align-items: center; gap: 10px; text-align: left;
    background: none; border: 0; padding: 0; color: inherit; font: inherit; cursor: pointer; min-width: 0;
  }
  .pick:disabled { cursor: default; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--text-3); opacity: 0.5; flex: none; }
  .dot.ready { background: var(--ok); opacity: 1; }
  .text { display: flex; flex-direction: column; min-width: 0; }
  .name { font-weight: 600; font-size: 13px; }
  .size { font-weight: 400; color: var(--text-3); font-size: 12px; margin-left: 4px; }
  .note { color: var(--text-3); font-size: 12px; }
  .bar { width: 110px; height: 6px; border-radius: 3px; background: var(--line); overflow: hidden; }
  .bar div { height: 100%; background: var(--accent); transition: width 0.3s; }
  .pct { font-size: 12px; color: var(--text-3); width: 34px; text-align: right; font-variant-numeric: tabular-nums; }
  .err { color: var(--bad); font-size: 12px; margin: 4px 0 0; }
</style>
