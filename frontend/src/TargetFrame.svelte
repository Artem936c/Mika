<script lang="ts">
  import Guide from './Guide.svelte';
  const grid = new URLSearchParams(location.search).get('grid') === '1';
  // A frame around the element the assistant is about to click.
  // The window itself is sized and placed by Rust; this only draws the border.
</script>

{#if grid}
  <Guide />
{:else}
  <div class="frame" aria-hidden="true"></div>
{/if}

<style>
  .frame {
    position: fixed;
    inset: 0;
    box-sizing: border-box;
    pointer-events: none;
    border: clamp(1px, 8vmin, 3px) solid var(--c);
    border-radius: min(9px, 22vmin);
    box-shadow:
      inset 0 0 0 1px rgb(11 13 25 / 80%),
      inset 0 0 10px rgba(var(--c-rgb), 0.35);
    animation: pulse 0.45s ease-in-out 2 alternate;
  }
  @media (forced-colors: active) {
    .frame {
      border-color: Highlight;
      animation: none;
    }
  }
  @keyframes pulse {
    to {
      border-color: var(--p);
      box-shadow:
        0 0 14px rgba(var(--p-rgb), 0.8),
        inset 0 0 10px rgba(var(--p-rgb), 0.35);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .frame {
      animation: none;
    }
  }
</style>
