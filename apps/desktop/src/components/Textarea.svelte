<script lang="ts">
  import type { HTMLTextareaAttributes } from 'svelte/elements';

  type Props = Omit<HTMLTextareaAttributes, 'value'> & { value?: string };

  let { value = '', rows = 2, class: className, ...rest }: Props = $props();
</script>

<textarea {...rest} {rows} {value} class={['draft-field', className]} data-slot="textarea"></textarea>

<style>
  .draft-field {
    display: block;
    width: 100%;
    min-width: 0;
    min-height: var(--yokai-field-min-height, 7rem);
    max-height: var(--yokai-field-max-height, 14rem);
    border: var(--yokai-stroke) solid var(--yokai-line);
    border-radius: var(--yokai-radius-box);
    padding: .75rem 1rem;
    field-sizing: content;
    resize: none;
    color: var(--yokai-text);
    background: var(--yokai-void);
    caret-color: var(--yokai-accent);
    font: 600 var(--text-yokai-md)/var(--text-yokai-md--line-height) var(--font-yokai-text);
  }

  .draft-field::placeholder { color: var(--yokai-text-3); }
  .draft-field::selection { background: var(--yokai-accent); color: var(--yokai-ink); }
  .draft-field:hover:not(:focus-visible) { border-color: var(--yokai-text-3); }
  .draft-field:focus-visible { border-color: var(--yokai-focus); outline: none; }
  .draft-field[aria-invalid='true'] { border-color: var(--yokai-danger); }
  .draft-field[aria-invalid='true']:focus-visible { border-color: var(--yokai-danger-hi); }
  .draft-field:disabled {
    pointer-events: none;
    border-color: var(--yokai-ink);
    color: var(--yokai-text-3);
    background: var(--yokai-raised);
  }
  @media (forced-colors: active) {
    .draft-field:focus-visible { outline: 2px solid Highlight; outline-offset: -2px; }
  }
</style>
