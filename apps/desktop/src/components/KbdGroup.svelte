<script lang="ts">
import type { HTMLAttributes } from 'svelte/elements';

let {
  children,
  class: className,
  ...rest
}: HTMLAttributes<HTMLSpanElement> = $props();
</script>

<span {...rest} class={['keycap-group', className]} data-slot="kbd-group"
  >{@render children?.()}</span
>

<style>
.keycap-group {
  display: inline-flex;
  align-items: center;
  gap: 0.125rem;
  vertical-align: middle;
}
</style>
