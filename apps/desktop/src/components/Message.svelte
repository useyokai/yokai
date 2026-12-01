<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLAttributes } from 'svelte/elements';

  type Props = HTMLAttributes<HTMLElement> & {
    align?: 'start' | 'end';
    speaker: string;
    time?: { label: string; datetime: string };
    avatar?: Snippet;
    footer?: Snippet;
  };

  let { align = 'start', speaker, time, avatar, footer, children, class: className, ...rest }: Props = $props();
</script>

<article {...rest} class={['message', className]} data-slot="message" data-align={align} data-footer={Boolean(footer)}>
  {#if avatar}
    <div class="message-avatar" data-slot="message-avatar">{@render avatar()}</div>
  {/if}
  <div class="message-content" data-slot="message-content">
    <header class="message-header" data-slot="message-header">
      <strong>{speaker}</strong>
      {#if time}<time datetime={time.datetime}>{time.label}</time>{/if}
    </header>
    {@render children?.()}
    {#if footer}
      <footer class="message-footer" data-slot="message-footer">{@render footer()}</footer>
    {/if}
  </div>
</article>

<style>
  .message { display: flex; width: 100%; min-width: 0; gap: .75rem; }
  .message[data-align='end'] { flex-direction: row-reverse; }
  .message-avatar { flex: none; align-self: end; display: flex; }
  .message[data-footer='true'] .message-avatar { margin-block-end: 1.5rem; }
  .message-content { display: flex; min-width: 0; width: 100%; flex-direction: column; gap: .5rem; overflow-wrap: anywhere; }
  .message[data-align='end'] .message-content { align-items: flex-end; }
  .message-header, .message-footer {
    display: flex;
    min-width: 0;
    gap: .5rem;
    color: var(--yokai-text-3);
    font: 500 var(--text-yokai-xs)/var(--text-yokai-xs--line-height) var(--font-yokai-text);
  }
  .message-header { align-items: baseline; }
  .message-header strong { color: var(--yokai-text-2); font-family: var(--font-yokai); font-style: italic; font-weight: 700; }
  .message-footer { align-items: center; }
</style>
