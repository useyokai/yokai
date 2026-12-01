<script lang="ts">
import type { Snippet } from 'svelte';
import type { HTMLAttributes } from 'svelte/elements';

type Props = HTMLAttributes<HTMLDivElement> & {
  variant?: 'default' | 'secondary' | 'muted' | 'outline' | 'danger' | 'ghost';
  align?: 'start' | 'end';
  reactions?: Snippet;
};

let {
  variant = 'default',
  align,
  reactions,
  children,
  class: className,
  ...rest
}: Props = $props();
</script>

<div
  {...rest}
  class={['bubble', className]}
  data-slot="bubble"
  data-variant={variant}
  data-align={align}
>
  <div class="bubble-content" data-slot="bubble-content">
    {@render children?.()}
  </div>
  {#if reactions}
    <div class="bubble-reactions" data-slot="bubble-reactions">
      {@render reactions()}
    </div>
  {/if}
</div>

<style>
.bubble {
  --bubble-cut: 0.75rem;
  --bubble-fill: var(--yokai-accent);
  --bubble-ink: var(--yokai-ink);
  --bubble-line: transparent;
  --bubble-shape: polygon(
    0 0,
    100% 0,
    100% 100%,
    var(--bubble-cut) 100%,
    0 calc(100% - var(--bubble-cut))
  );
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
  width: fit-content;
  max-width: 80%;
  min-width: 0;
  align-self: flex-start;
}
.bubble[data-align="end"],
:global([data-slot="message"][data-align="end"]) .bubble:not([data-align]) {
  --bubble-shape: polygon(
    0 0,
    100% 0,
    100% calc(100% - var(--bubble-cut)),
    calc(100% - var(--bubble-cut)) 100%,
    0 100%
  );
  align-self: flex-end;
}
.bubble[data-variant="secondary"] {
  --bubble-fill: var(--yokai-raised);
  --bubble-ink: var(--yokai-text);
}
.bubble[data-variant="muted"] {
  --bubble-fill: var(--yokai-surface);
  --bubble-ink: var(--yokai-text-2);
}
.bubble[data-variant="outline"],
.bubble[data-variant="danger"],
.bubble[data-variant="ghost"] {
  --bubble-shape: none;
}
.bubble[data-variant="outline"] {
  --bubble-fill: var(--yokai-void);
  --bubble-ink: var(--yokai-text);
  --bubble-line: var(--yokai-line);
}
.bubble[data-variant="danger"] {
  --bubble-fill: var(--yokai-void);
  --bubble-ink: var(--yokai-danger);
  --bubble-line: var(--yokai-danger);
}
.bubble[data-variant="ghost"] {
  --bubble-fill: transparent;
  --bubble-ink: var(--yokai-text);
  max-width: 100%;
}
.bubble[data-variant="ghost"] .bubble-content {
  padding: 0;
  border: 0;
}

.bubble-content {
  min-width: 0;
  padding: 0.625rem 1rem;
  border: var(--yokai-stroke-thin) solid var(--bubble-line);
  border-radius: var(--yokai-radius-box);
  clip-path: var(--bubble-shape);
  background: var(--bubble-fill);
  color: var(--bubble-ink);
  font: 500 var(--text-yokai-md) / 1.55 var(--font-yokai-text);
  overflow-wrap: anywhere;
}
.bubble-reactions {
  align-self: flex-end;
  padding: 0.15rem 0.5rem;
  background: var(--yokai-raised);
  color: var(--yokai-text-2);
  font:
    600 var(--text-yokai-xs) / var(--text-yokai-xs--line-height)
    var(--font-yokai-text);
  font-variant-numeric: tabular-nums;
}
@media (max-width: 34rem) {
  .bubble {
    max-width: 96%;
  }
}
</style>
