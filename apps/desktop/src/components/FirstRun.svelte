<script lang="ts">
  import type { SetupState } from '../generated/desktop-contract';
  import Button from './Button.svelte';

  let { state, create, check, failed, oncreate, oncheck }: {
    state: SetupState;
    create: boolean;
    check: boolean;
    failed: boolean;
    oncreate: () => void;
    oncheck: () => void;
  } = $props();
</script>

<section class="setup" aria-label="Yokai setup">
  {#if state === 'ready' || state === 'creating'}
    <button class="new-instance" type="button" aria-labelledby="new-instance-title"
      aria-describedby="new-instance-description" disabled={!create} onclick={oncreate}>
      <span class="plus" aria-hidden="true">+</span>
      <span id="new-instance-title" class="card-title">
        {state === 'creating' ? 'Creating Instance…' : 'New Instance'}
      </span>
      <span id="new-instance-description" class="card-description">Create a fresh setup for Yokai.</span>
    </button>
    {#if state === 'creating'}
      <p class="sr-only" role="status">Creating Instance…</p>
    {:else if failed}
      <p class="setup-message" role="status">Could not start setup. Check your Yokai installation and try again.</p>
    {/if}
  {:else}
    <div class="setup-recovery">
      <h2>Instance setup interrupted</h2>
      {#if state === 'checking'}
        <p class="quiet" role="status">Checking the existing setup…</p>
      {:else if state === 'unavailable'}
        <p class="quiet" role="status">Setup needs attention. Your existing setup has been kept.</p>
      {:else}
        <p class="quiet" role="status">
          {failed
            ? 'Yokai could not confirm the original setup. Your setup has been kept.'
            : 'Check the existing setup to continue.'}
        </p>
        <Button disabled={!check} onclick={oncheck}>Check setup</Button>
      {/if}
    </div>
  {/if}
</section>

<style>
  .setup {
    display: grid;
    align-content: center;
    justify-items: center;
    gap: 0.75rem;
    min-height: 0;
    padding: 1.5rem;
    overflow: auto;
  }

  .new-instance, .setup-recovery {
    display: grid;
    justify-items: start;
    box-sizing: border-box;
    border: var(--yokai-stroke-thin) solid var(--yokai-line);
    border-radius: var(--yokai-radius-box);
    background: var(--yokai-surface);
    text-align: left;
  }

  .new-instance, .setup-message {
    width: min(100%, 22rem);
  }

  .new-instance {
    gap: 0.45rem;
    padding: 1.25rem;
    background-image: var(--yokai-hatch);
    cursor: pointer;
  }

  .setup-recovery {
    gap: 0.65rem;
    width: min(100%, 29.5rem);
    padding: 2rem;
  }

  .new-instance:hover:enabled {
    border-color: var(--yokai-accent);
    background-color: var(--yokai-raised);
  }

  .new-instance:disabled { cursor: default; opacity: .54; }
  .new-instance:focus-visible {
    outline: var(--yokai-stroke-thin) solid var(--yokai-focus);
    outline-offset: var(--yokai-inset);
  }

  .plus {
    color: var(--yokai-accent);
    font-size: 2rem;
    font-weight: 500;
    line-height: 1;
  }

  .card-title, h2 {
    color: inherit;
    font-family: var(--font-yokai);
    font-style: italic;
    font-weight: 900;
    line-height: 1.1;
  }

  .card-title {
    font-size: 1.25rem;
  }

  h2 {
    font-size: 1.55rem;
  }

  .card-description, .setup-message {
    color: var(--yokai-text-2);
  }

  .card-description {
    font-size: 0.875rem;
  }

  .setup-message {
    font-size: 0.95rem;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
