<script lang="ts">
  import type { HTMLButtonAttributes } from 'svelte/elements';

  type Props = HTMLButtonAttributes & {
    variant?: 'primary' | 'secondary';
    cut?: 'end' | 'none';
  };

  let { children, type = 'button', variant = 'secondary', cut = 'end', class: className, ...rest }: Props = $props();
</script>

<button {...rest} {type} class={['slab-button', className]} data-variant={variant} data-cut={cut}>
  {@render children?.()}
</button>

<style>
  .slab-button {
    --slab-fill: var(--yokai-raised);
    --slab-hover: var(--yokai-lifted);
    --slab-pressed: var(--yokai-raised);
    --slab-hatch: var(--yokai-hatch);
    --slab-text: var(--yokai-text);
    --slab-edge: var(--yokai-line);
    --cut: calc(2.6rem * tan(var(--yokai-slant)));
    position: relative;
    isolation: isolate;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: .55rem;
    min-height: 2.75rem;
    padding: .45rem 1rem;
    border: 0;
    color: var(--slab-text);
    background: transparent;
    font: italic 800 var(--text-yokai-md)/var(--text-yokai-md--line-height) var(--font-yokai);
    cursor: pointer;
    transition: transform var(--yokai-dur-base) var(--yokai-ease-spring);
  }

  .slab-button::before, .slab-button::after {
    content: '';
    position: absolute;
    z-index: -1;
    border-radius: var(--yokai-radius);
    clip-path: polygon(0 0, 100% 0, 100% calc(100% - var(--cut)), calc(100% - var(--cut)) 100%, 0 100%);
    transition: background-color var(--yokai-dur-fast) var(--yokai-ease-out);
  }

  .slab-button::before { inset: 0; background: var(--slab-edge); }
  .slab-button::after {
    inset: 1px;
    background-color: var(--slab-fill);
    background-image: var(--slab-sheen, none), var(--slab-hatch);
    background-repeat: no-repeat, repeat;
    background-size: 45% 100%, auto;
    background-position: -100% 0, 0 0;
  }
  .slab-button[data-cut='none'] { --cut: 0px; }
  .slab-button[data-variant='primary'] {
    --slab-fill: var(--yokai-accent);
    --slab-hover: var(--yokai-accent-hi);
    --slab-pressed: var(--yokai-accent-lo);
    --slab-hatch: none;
    --slab-edge: var(--yokai-accent);
    --slab-text: var(--yokai-ink);
  }
  .slab-button:hover:enabled::after { background-color: var(--slab-hover); }
  .slab-button:active:enabled::after { background-color: var(--slab-pressed); }
  .slab-button:active:enabled {
    transform: scale(var(--yokai-press-scale));
    transition-duration: var(--yokai-dur-instant);
    transition-timing-function: var(--yokai-ease-out);
  }
  .slab-button:focus-visible {
    outline: var(--yokai-stroke-thin) solid var(--yokai-focus);
    outline-offset: var(--yokai-inset);
    box-shadow: 0 0 0 var(--yokai-inset) var(--yokai-ink);
  }
  .slab-button:disabled { opacity: .54; cursor: default; }

  @media (hover: hover) and (prefers-reduced-motion: no-preference) {
    .slab-button:hover:enabled:not([aria-disabled='true'])::after {
      --slab-sheen: linear-gradient(
        calc(90deg + var(--yokai-slant)),
        transparent 25%,
        rgb(255 255 255 / .42) 50%,
        transparent 75%
      );
      animation: var(--animate-yokai-sheen);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .slab-button { transition-property: none; }
    .slab-button:active:enabled { transform: none; }
  }
</style>
