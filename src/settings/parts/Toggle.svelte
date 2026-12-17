<script lang="ts">
  let { checked = $bindable(false), disabled = false, onchange }: { checked?: boolean; disabled?: boolean; onchange?: (v: boolean) => void } = $props();
</script>

<button
  class="toggle"
  class:on={checked}
  role="switch"
  aria-label="toggle"
  aria-checked={checked}
  {disabled}
  onclick={() => {
    checked = !checked;
    onchange?.(checked);
  }}
>
  <span></span>
</button>

<style>
  .toggle {
    width: 42px;
    height: 24px;
    border-radius: 999px;
    background: var(--line-2);
    position: relative;
    flex: none;
    transition: background 0.2s;
  }
  .toggle span {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.3);
    transition: transform 0.2s var(--ease);
  }
  .toggle.on {
    background: var(--grad);
  }
  .toggle.on span {
    transform: translateX(18px);
  }
  .toggle:disabled {
    opacity: 0.5;
  }
</style>
