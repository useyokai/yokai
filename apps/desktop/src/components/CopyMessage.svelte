<script lang="ts">
  import { onDestroy } from 'svelte';
  import Icon from './Icon.svelte';
  import Tooltip from './Tooltip.svelte';

  let { text }: { text: string } = $props();
  let copied = $state(false);
  let failed = $state(false);
  let copying = false;
  let disposed = false;
  let reset: ReturnType<typeof setTimeout> | undefined;

  onDestroy(() => {
    disposed = true;
    clearTimeout(reset);
  });

  async function copy() {
    if (copying) return;
    copying = true;
    clearTimeout(reset);
    copied = false;
    failed = false;
    try {
      await navigator.clipboard.writeText(text);
      if (disposed) return;
      copied = true;
      reset = setTimeout(() => { copied = false; }, 1600);
    } catch {
      if (!disposed) failed = true;
    } finally {
      copying = false;
    }
  }
</script>

<div class="copy">
  <Tooltip label={copied ? 'Message copied' : 'Copy message'}>
    <button type="button" aria-label="Copy message" data-copied={copied} onclick={copy}>
      <span class="icon"><Icon name={copied ? 'check' : 'copy'} /></span>
    </button>
  </Tooltip>
  <span class="status" class:visually-hidden={!failed} role="status">
    {failed ? 'Could not copy' : copied ? 'Message copied' : ''}
  </span>
</div>

<style>
  .copy {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: .25rem;
    opacity: 0;
    transition: opacity var(--yokai-dur-fast) var(--yokai-ease-out);
  }
  :global([data-slot='message']):hover .copy,
  .copy:focus-within,
  .copy:has([data-copied='true'], [data-slot='tooltip-content']:popover-open) { opacity: 1; }
  button {
    display: inline-grid;
    place-items: center;
    inline-size: 1.75rem;
    block-size: 1.75rem;
    border: 0;
    padding: 0;
    color: var(--yokai-text-2);
    background: transparent;
    font-size: .85rem;
    cursor: pointer;
  }
  button:hover { background: var(--yokai-raised); color: var(--yokai-text); }
  button:focus-visible { outline: var(--yokai-stroke-thin) solid var(--yokai-focus); outline-offset: 1px; }
  .icon { display: flex; }
  button[data-copied='true'] .icon {
    color: var(--yokai-accent-mint);
    animation: check-enter var(--yokai-dur-fast) var(--yokai-ease-out);
  }
  @keyframes check-enter { from { opacity: .45; scale: .8; } }
  .status { color: var(--yokai-text-2); }
  .visually-hidden { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  @media (hover: none) {
    .copy { opacity: 1; }
  }
  @media (prefers-reduced-motion: reduce) {
    .copy { transition: none; }
    button[data-copied='true'] .icon { animation: none; }
  }
</style>
