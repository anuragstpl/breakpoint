<script lang="ts">
  import type { Snippet } from "svelte";
  let { title, desc = "", children, stack = false }: { title: string; desc?: string; children: Snippet; stack?: boolean } = $props();
</script>

<div class="row" class:stack>
  <div class="text">
    <div class="t">{title}</div>
    {#if desc}<div class="d">{desc}</div>{/if}
  </div>
  <div class="ctl">{@render children()}</div>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 24px;
    padding: 14px 0;
    border-bottom: 1px solid var(--line);
  }
  .row:last-child {
    border-bottom: 0;
  }
  .row.stack {
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .t {
    font-weight: 600;
  }
  .d {
    margin-top: 3px;
    color: var(--text-2);
    font-size: 13px;
    line-height: 1.45;
  }
  .ctl {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }
  .stack .ctl {
    flex: 1;
  }
</style>
