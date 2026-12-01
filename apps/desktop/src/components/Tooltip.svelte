<script module lang="ts">
  let closeActiveTooltip: (() => void) | undefined;
  let lastClosedAt = -Infinity;
</script>

<script lang="ts">
  import { onDestroy, type Snippet } from 'svelte';

  let { label, children }: {
    label: string;
    children: Snippet;
  } = $props();
  let wrapper = $state<HTMLSpanElement>();
  let popup = $state<HTMLSpanElement>();
  let timer: ReturnType<typeof setTimeout> | undefined;

  function hide() {
    clearTimeout(timer);
    if (closeActiveTooltip !== hide) return;
    closeActiveTooltip = undefined;
    lastClosedAt = performance.now();
    if (popup?.matches(':popover-open')) popup.hidePopover();
    document.removeEventListener('keydown', onEscape, true);
  }

  function onEscape(event: KeyboardEvent) {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    hide();
  }

  function show() {
    const trigger = wrapper?.querySelector('button:not(:disabled)');
    if (!(trigger instanceof HTMLButtonElement) || !popup || closeActiveTooltip === hide) return;
    closeActiveTooltip?.();
    popup.showPopover({ source: trigger });
    closeActiveTooltip = hide;
    document.addEventListener('keydown', onEscape, true);
  }

  function enter(event: PointerEvent) {
    if (event.pointerType === 'touch') return;
    clearTimeout(timer);
    if (closeActiveTooltip || performance.now() - lastClosedAt < 350) show();
    else timer = setTimeout(show, 400);
  }

  function leave() {
    clearTimeout(timer);
    if (closeActiveTooltip === hide && !wrapper?.matches(':has(:focus-visible)')) {
      timer = setTimeout(hide, 120);
    }
  }

  function focus(event: FocusEvent) {
    if (!(event.target instanceof HTMLElement) || !event.target.matches(':focus-visible')) return;
    clearTimeout(timer);
    show();
  }

  onDestroy(hide);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions (The nested button owns focus and activation.) -->
<span class="trigger" bind:this={wrapper}
  onpointerenter={enter} onpointerleave={leave} onpointerdown={hide}
  onfocusin={focus} onfocusout={hide} onkeydown={(event) => {
    if (event.key === 'Enter' || event.key === ' ') hide();
  }}>
  {@render children()}
  <span class="tip" role="tooltip" data-slot="tooltip-content" popover="manual" bind:this={popup}>
    <span>{label}</span>
  </span>
</span>

<style>
  .trigger { display: inline-flex; }
  .tip {
    --tip-cut: calc(var(--height-yokai-sm) * tan(var(--yokai-slant)));
    --tip-shape: polygon(var(--tip-cut) 0, 100% 0, calc(100% - var(--tip-cut)) 100%, 0 100%);
    position: fixed;
    position-area: bottom;
    position-try-fallbacks: flip-block;
    position-visibility: anchors-visible;
    justify-self: anchor-center;
    align-self: start;
    inset: auto;
    margin: .5rem 0;
    inline-size: max-content;
    max-inline-size: calc(100vw - 1rem);
    border: 0;
    padding: var(--yokai-stroke-thin);
    clip-path: var(--tip-shape);
    background: var(--yokai-ink);
    color: var(--yokai-ink);
    transform-origin: top;
  }
  .tip:popover-open { display: inline-flex; animation: tip-enter var(--yokai-dur-fast) var(--yokai-ease-out); }
  .tip span {
    display: inline-flex;
    align-items: center;
    block-size: calc(var(--height-yokai-sm) - 2 * var(--yokai-stroke-thin));
    padding-inline: calc(.625rem + var(--tip-cut) / 2);
    clip-path: var(--tip-shape);
    background: var(--yokai-text);
    font: italic 700 var(--text-yokai-xs)/var(--text-yokai-xs--line-height) var(--font-yokai);
    white-space: nowrap;
  }
  @keyframes tip-enter { from { opacity: 0; scale: .94 .85; } }
  @keyframes tip-fade { from { opacity: 0; } }
  @media (prefers-reduced-motion: reduce) {
    .tip:popover-open { animation-name: tip-fade; }
  }
</style>
