<script lang="ts">
import type { Snippet } from 'svelte';
import type { HTMLAttributes } from 'svelte/elements';

type Props = HTMLAttributes<HTMLDivElement> & {
  variant?: 'default' | 'separator' | 'border';
  icon?: Snippet;
};
let {
  variant = 'default',
  icon,
  children,
  class: className,
  ...rest
}: Props = $props();
</script>

<div
  {...rest}
  class={['marker', className]}
  data-slot="marker"
  data-variant={variant}
>
  {#if icon}
    <span class="marker-icon" data-slot="marker-icon" aria-hidden="true"
      >{@render icon()}</span
    >
  {/if}
  <span class="marker-content" data-slot="marker-content"
    >{@render children?.()}</span
  >
</div>

<style>
.marker {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  min-height: 1rem;
  color: var(--yokai-text-3);
  font:
    italic 700 var(--text-yokai-xs) / var(--text-yokai-xs--line-height)
    var(--font-yokai);
}
.marker[data-variant="separator"]::before,
.marker[data-variant="separator"]::after {
  height: var(--yokai-stroke-thin);
  min-width: 0;
  flex: 1;
  background: var(--yokai-line);
  content: "";
}
.marker[data-variant="separator"] .marker-content {
  text-align: center;
}
.marker[data-variant="border"] {
  padding-block-end: 0.5rem;
  border-block-end: var(--yokai-stroke-thin) solid var(--yokai-line);
}
.marker-icon {
  display: flex;
  flex: none;
}
.marker-content {
  min-width: 0;
  overflow-wrap: anywhere;
}
</style>
