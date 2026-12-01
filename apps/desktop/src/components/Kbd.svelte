<script lang="ts">
  import type { HTMLAttributes } from 'svelte/elements';

  let { children, class: className, ...rest }: HTMLAttributes<HTMLElement> = $props();
</script>

<kbd {...rest} class={['keycap', className]} data-slot="kbd">{@render children?.()}</kbd>

<style>
  .keycap {
    --key-height: 1.7em;
    --key-stroke: var(--yokai-stroke-thin);
    --key-slope: tan(var(--yokai-slant));
    --key-cut: calc(var(--key-height) * var(--key-slope));
    position: relative;
    isolation: isolate;
    display: inline-flex;
    min-inline-size: 2.2em;
    block-size: var(--key-height);
    align-items: center;
    justify-content: center;
    padding-inline: calc(.35em + var(--key-cut) / 2);
    border-radius: var(--yokai-radius);
    clip-path: polygon(var(--key-cut) 0, 100% 0, calc(100% - var(--key-cut)) 100%, 0 100%);
    background: var(--yokai-ink);
    color: var(--yokai-text-2);
    font: normal 600 .8em/1 var(--font-yokai-text);
    letter-spacing: .04em;
    vertical-align: middle;
    white-space: nowrap;
  }

  .keycap::before {
    /* Move the fill in by one outline width, perpendicular to the slanted edges. */
    --key-inset: calc(var(--key-stroke) / cos(var(--yokai-slant)));
    --key-near: calc(var(--key-stroke) * var(--key-slope) + var(--key-inset));
    --key-far: calc((var(--key-height) - var(--key-stroke)) * var(--key-slope) + var(--key-inset));
    position: absolute;
    z-index: -1;
    inset: 0;
    border: var(--key-stroke) solid transparent;
    border-radius: inherit;
    clip-path: polygon(
      var(--key-far) var(--key-stroke),
      calc(100% - var(--key-near)) var(--key-stroke),
      calc(100% - var(--key-far)) calc(100% - var(--key-stroke)),
      var(--key-near) calc(100% - var(--key-stroke))
    );
    background: var(--yokai-raised) padding-box;
    pointer-events: none;
    content: '';
  }

  .keycap :global(svg) { width: 1em; height: 1em; }
</style>
