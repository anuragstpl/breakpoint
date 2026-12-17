<script lang="ts">
  let { value = $bindable(), options, onchange }: { value: string; options: { value: string; label: string }[]; onchange?: (v: string) => void } = $props();
</script>

<div class="seg">
  {#each options as o}
    <button class:on={value === o.value} onclick={() => { value = o.value; onchange?.(o.value); }}>{o.label}</button>
  {/each}
</div>

<style>
  .seg {
    display: inline-flex;
    padding: 3px;
    border-radius: 11px;
    background: var(--card-2);
    border: 1px solid var(--line);
  }
  button {
    height: 30px;
    padding: 0 14px;
    border-radius: 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-2);
    transition: background 0.2s, color 0.2s;
  }
  button.on {
    background: var(--panel-solid);
    color: var(--text);
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.2);
  }
</style>
