<script lang="ts">
  import { prettyHotkey } from "../../lib/ipc";
  let { value = $bindable(), onchange }: { value: string; onchange?: (v: string) => void } = $props();
  let recording = $state(false);

  function keyName(e: KeyboardEvent): string | null {
    const c = e.code;
    if (c.startsWith("Key")) return c.slice(3);
    if (c.startsWith("Digit")) return c.slice(5);
    if (/^F\d+$/.test(c)) return c;
    const map: Record<string, string> = {
      Space: "Space", Enter: "Enter", Backquote: "`", Minus: "-", Equal: "=", Slash: "/", Backslash: "\\",
      Period: ".", Comma: ",", Semicolon: ";", Quote: "'", BracketLeft: "[", BracketRight: "]",
      ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right", Home: "Home", End: "End",
      PageUp: "PageUp", PageDown: "PageDown", Insert: "Insert", Delete: "Delete", Pause: "Pause",
    };
    return map[c] ?? null;
  }

  function onKey(e: KeyboardEvent) {
    if (!recording) return;
    e.preventDefault();
    if (e.key === "Escape") {
      recording = false;
      return;
    }
    const key = keyName(e);
    if (!key) return; // a modifier on its own: keep waiting
    const mods: string[] = [];
    if (e.ctrlKey) mods.push("Control");
    if (e.altKey) mods.push("Alt");
    if (e.shiftKey) mods.push("Shift");
    if (e.metaKey) mods.push("Super");
    if (!mods.length) return; // a global shortcut needs a modifier
    value = [...mods, key].join("+");
    recording = false;
    onchange?.(value);
  }
</script>

<svelte:window onkeydown={onKey} />

<button class="hk" class:rec={recording} onclick={() => (recording = !recording)}>
  {#if recording}
    Press the new shortcut…
  {:else}
    {#each prettyHotkey(value).split("+") as k}<kbd>{k}</kbd>{/each}
  {/if}
</button>

<style>
  .hk {
    min-width: 200px;
    height: 38px;
    padding: 0 12px;
    border-radius: 10px;
    border: 1px dashed var(--line-2);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    color: var(--text-2);
  }
  .hk.rec {
    border-color: var(--accent);
    color: var(--accent);
    animation: pulse 1.2s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent) 25%, transparent);
    }
  }
</style>
