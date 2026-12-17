<script lang="ts">
  // The bar folded down into a ball, in the style picked in Settings → Appearance.
  import Globe from "./balls/Globe.svelte";
  import Wave from "./balls/Wave.svelte";
  import Eye from "./balls/Eye.svelte";
  import Rings from "./balls/Rings.svelte";
  import Liquid from "./balls/Liquid.svelte";
  import Pixel from "./balls/Pixel.svelte";

  let {
    look = "globe",
    state = "listening",
    level = 0,
    size = 56,
    step = 0,
    action = "",
  }: { look?: string; state?: string; level?: number; size?: number; step?: number; action?: string } = $props();
</script>

{#if look === "wave"}
  <Wave {state} {level} {size} />
{:else if look === "eye"}
  <Eye {state} {level} {size} />
{:else if look === "rings"}
  <Rings {state} {level} {size} {step} {action} />
{:else if look === "liquid"}
  <Liquid {state} {level} {size} />
{:else if look === "pixel"}
  <Pixel {state} {level} {size} />
{:else}
  <Globe {state} {level} {size} />
{/if}
