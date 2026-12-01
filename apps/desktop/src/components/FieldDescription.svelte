<script lang="ts">
import type { HTMLAttributes } from 'svelte/elements';

let {
  children,
  class: className,
  ...rest
}: HTMLAttributes<HTMLParagraphElement> = $props();
</script>

<p
  {...rest}
  class={['field-description', className]}
  data-slot="field-description"
>
  {@render children?.()}
</p>

<style>
.field-description {
  color: var(--yokai-text-2);
  font:
    500 var(--text-yokai-xs) / var(--text-yokai-xs--line-height)
    var(--font-yokai-text);
}
</style>
