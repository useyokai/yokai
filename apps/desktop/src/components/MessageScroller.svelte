<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import Button from './Button.svelte';
  import Icon from './Icon.svelte';
  import Tooltip from './Tooltip.svelte';

  let { labelledBy, children }: { labelledBy: string; children: Snippet } = $props();
  const followThreshold = 48;
  let viewport: HTMLDivElement;
  let content: HTMLDivElement;
  let thumb = $state<HTMLDivElement>();
  let following = $state(true);
  let overflow = $state(false);
  let thumbShare = $state(100);
  let progress = $state(0);
  let scrolling = $state(false);
  let dragging = $state(false);
  let previousEnd = 0;
  let drag: { pointerId: number; offset: number } | undefined;
  let scrollTimeout: ReturnType<typeof setTimeout> | undefined;

  function scrollEnd() {
    return Math.max(0, viewport.scrollHeight - viewport.clientHeight);
  }

  function trackScroll() {
    const end = scrollEnd();
    const top = viewport.scrollTop;
    // A scroll event can arrive after the DOM grows but before ResizeObserver runs.
    following = Math.min(previousEnd, end) - top <= followThreshold;
    overflow = end > 0;
    thumbShare = overflow ? 100 * viewport.clientHeight / viewport.scrollHeight : 100;
    progress = overflow ? Math.min(1, Math.max(0, top / end)) : 0;
  }

  function onScroll() {
    trackScroll();
    scrolling = true;
    clearTimeout(scrollTimeout);
    scrollTimeout = setTimeout(() => { scrolling = false; }, 400);
  }

  function startDrag(event: PointerEvent) {
    if (!thumb || !event.isPrimary || event.button !== 0) return;
    const track = event.currentTarget as HTMLDivElement;
    const bounds = thumb.getBoundingClientRect();
    drag = {
      pointerId: event.pointerId,
      offset: event.target === thumb ? event.clientY - bounds.top : bounds.height / 2,
    };
    event.preventDefault();
    track.setPointerCapture(event.pointerId);
    dragging = true;
    moveThumb(event);
  }

  function moveThumb(event: PointerEvent) {
    if (!thumb || !drag || event.pointerId !== drag.pointerId) return;
    const track = (event.currentTarget as HTMLDivElement).getBoundingClientRect();
    const travel = track.height - thumb.getBoundingClientRect().height;
    if (travel <= 0) return;
    viewport.scrollTop = (event.clientY - track.top - drag.offset) / travel * scrollEnd();
  }

  function stopDrag(event: PointerEvent) {
    if (event.pointerId !== drag?.pointerId) return;
    drag = undefined;
    dragging = false;
  }

  function scrollTrack(event: WheelEvent) {
    const mode = event.deltaMode;
    if (event.ctrlKey || event.deltaY === 0) return;
    const unit = mode === WheelEvent.DOM_DELTA_LINE ? 16
      : mode === WheelEvent.DOM_DELTA_PAGE ? viewport.clientHeight : 1;
    viewport.scrollTop += event.deltaY * unit;
  }

  function jumpToNewest() {
    viewport.focus({ preventScroll: true });
    viewport.scrollTop = scrollEnd();
    following = true;
  }

  onMount(() => {
    previousEnd = scrollEnd();
    viewport.scrollTop = previousEnd;

    const observer = new ResizeObserver(() => {
      const end = scrollEnd();
      const stayedNearEnd = Math.min(previousEnd, end) - viewport.scrollTop <= followThreshold;
      if (following && stayedNearEnd) viewport.scrollTop = end;
      previousEnd = end;
      trackScroll();
    });
    observer.observe(viewport);
    observer.observe(content);
    return () => {
      observer.disconnect();
      clearTimeout(scrollTimeout);
    };
  });
</script>

<div class="scroller" data-slot="message-scroller">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users need to scroll the transcript.) -->
  <div
    class="viewport"
    data-slot="message-scroller-viewport"
    role="region"
    aria-labelledby={labelledBy}
    tabindex="0"
    bind:this={viewport}
    onscroll={onScroll}
  >
    <div class="content" data-slot="message-scroller-content" bind:this={content}>
      {@render children()}
    </div>
  </div>
  {#if overflow}
    <div
      class="scrollbar"
      data-slot="scroll-area-scrollbar"
      data-scrolling={scrolling}
      data-dragging={dragging}
      aria-hidden="true"
      onpointerdown={startDrag}
      onpointermove={moveThumb}
      onlostpointercapture={stopDrag}
      onwheel={scrollTrack}
    >
      <div
        class="thumb"
        data-slot="scroll-area-thumb"
        style:--thumb-share={thumbShare + '%'}
        style:--thumb-progress={progress}
        bind:this={thumb}
      ></div>
    </div>
  {/if}
  {#if !following}
    <div class="scroller-jump" data-slot="message-scroller-button">
      <Tooltip label="Scroll to the newest">
        <Button cut="none" aria-label="Scroll to the newest" onclick={jumpToNewest}>
          <Icon name="arrow-down" />
        </Button>
      </Tooltip>
    </div>
  {/if}
</div>

<style>
  .scroller {
    --scrollbar-width: .625rem;
    position: relative;
    display: grid;
    min-height: 0;
    min-width: 0;
    grid-template-rows: minmax(0, 1fr);
  }
  .viewport {
    min-height: 0;
    min-width: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: none;
    padding-inline: var(--scrollbar-width);
  }
  .viewport:focus-visible { outline: var(--yokai-stroke-thin) solid var(--yokai-focus); outline-offset: -2px; }
  .content { display: flow-root; min-height: 100%; }
  .scrollbar {
    position: absolute;
    inset-block: .125rem;
    inset-inline-end: 0;
    width: var(--scrollbar-width);
    opacity: 0;
    pointer-events: none;
    touch-action: none;
    user-select: none;
    transition: opacity var(--yokai-dur-fast) var(--yokai-ease-out);
  }
  .scroller:hover .scrollbar,
  .viewport:focus-visible + .scrollbar,
  .scrollbar[data-scrolling='true'],
  .scrollbar[data-dragging='true'] {
    opacity: 1;
    pointer-events: auto;
  }
  .scrollbar[data-scrolling='true'] { transition-duration: 0s; }
  .thumb {
    --thumb-height: min(100%, max(1rem, var(--thumb-share)));
    position: absolute;
    inset-block-start: calc((100% - var(--thumb-height)) * var(--thumb-progress));
    inset-inline: .125rem;
    height: var(--thumb-height);
  }
  .thumb::before {
    --thumb-cut: calc(.375rem * tan(var(--yokai-slant)));
    position: absolute;
    inset: 0;
    background: var(--yokai-text-3);
    clip-path: polygon(var(--thumb-cut) 0, 100% 0, calc(100% - var(--thumb-cut)) 100%, 0 100%);
    content: '';
    transition: background-color var(--yokai-dur-fast);
  }
  .thumb:hover::before { background: var(--yokai-text-2); }
  .scrollbar[data-dragging='true'] .thumb::before { background: var(--yokai-accent); }
  @media (prefers-reduced-motion: reduce) {
    .scrollbar, .thumb::before { transition: none; }
  }
  @media (forced-colors: active) {
    .viewport { padding-inline: 0; scrollbar-width: auto; scrollbar-gutter: stable both-edges; }
    .scrollbar { display: none; }
  }
  .scroller-jump { position: absolute; z-index: var(--z-index-yokai-raised); inset-inline-start: 50%; inset-block-end: 1rem; translate: -50% 0; }
</style>
