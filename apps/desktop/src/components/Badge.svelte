<script lang="ts">
import type { HTMLAttributes } from 'svelte/elements';

type Props = HTMLAttributes<HTMLSpanElement> & {
  tone?: 'neutral' | 'ready' | 'attention';
};

let { children, tone = 'neutral', class: className, ...rest }: Props = $props();
</script>

<span {...rest} class={['status-badge', className]} data-tone={tone}>
  <span class="dot" aria-hidden="true"></span>
  {@render children?.()}
</span>

<style>
.status-badge {
  --tone: var(--yokai-text-2);
  --badge-cut: calc(1.72rem * tan(var(--yokai-slant)));
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  width: fit-content;
  border-radius: var(--yokai-radius);
  clip-path: polygon(
    var(--badge-cut) 0,
    100% 0,
    calc(100% - var(--badge-cut)) 100%,
    0 100%
  );
  background: color-mix(in srgb, var(--tone) 14%, var(--yokai-surface));
  color: var(--tone);
  padding: 0.19rem 0.75rem 0.22rem;
  font:
    italic 900 var(--text-yokai-xs) / var(--text-yokai-xs--line-height)
    var(--font-yokai);
  text-transform: uppercase;
  letter-spacing: 0.06em;
}

.status-badge[data-tone="ready"] {
  --tone: var(--yokai-accent-mint);
}
.status-badge[data-tone="attention"] {
  --tone: var(--yokai-accent-amber);
}
.dot {
  width: 0.4rem;
  height: 0.4rem;
  flex: none;
  border-radius: 50%;
  background: currentColor;
}
</style>
