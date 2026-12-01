<script lang="ts">
  import type { HTMLAttributes } from 'svelte/elements';

  type Props = HTMLAttributes<HTMLSpanElement> & {
    size?: 'sm' | 'md' | 'lg';
    src?: string;
    label?: string;
    initials?: string;
  };

  let { size = 'md', src, label, initials, children, class: className, ...rest }: Props = $props();
  let image: HTMLImageElement | undefined = $state();
  let loadedImage: HTMLImageElement | undefined = $state();
  let showImage = $derived(image !== undefined && image === loadedImage);
</script>

<span
  {...rest}
  class={['avatar', className]}
  data-slot="avatar"
  data-size={size}
  role={label ? 'img' : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : true}
>
  {#if src}
    {#key src}
      <img
        bind:this={image}
        {src}
        alt=""
        data-slot="avatar-image"
        class:loaded={showImage}
        onload={event => { if (image === event.currentTarget) loadedImage = image; }}
        onerror={event => { if (image === event.currentTarget) loadedImage = undefined; }}
      />
    {/key}
  {/if}
  {#if !showImage}
    <span class="fallback" data-slot="avatar-fallback" aria-hidden="true">
      {#if children}{@render children()}{:else}{initials}{/if}
    </span>
  {/if}
</span>

<style>
  .avatar {
    --avatar-size: var(--height-yokai-md);
    --avatar-text-size: var(--text-yokai-sm);
    --avatar-line-height: var(--text-yokai-sm--line-height);
    position: relative;
    display: inline-grid;
    box-sizing: border-box;
    place-items: center;
    flex: none;
    width: var(--avatar-size);
    height: var(--avatar-size);
    border: var(--yokai-stroke) solid var(--yokai-ink);
    border-radius: var(--radius-yokai-round);
    outline: var(--yokai-stroke-thin) solid var(--yokai-line);
    background: var(--yokai-raised);
    color: var(--yokai-text-2);
    user-select: none;
  }

  .avatar[data-size='sm'] {
    --avatar-size: var(--height-yokai-sm);
    --avatar-text-size: var(--text-yokai-xs);
    --avatar-line-height: var(--text-yokai-xs--line-height);
  }

  .avatar[data-size='lg'] {
    --avatar-size: var(--height-yokai-lg);
    --avatar-text-size: var(--text-yokai-md);
    --avatar-line-height: var(--text-yokai-md--line-height);
  }

  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    object-fit: cover;
    visibility: hidden;
  }

  img.loaded { visibility: visible; }

  .fallback {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    font: italic 900 var(--avatar-text-size)/var(--avatar-line-height) var(--font-yokai);
    text-transform: uppercase;
  }
</style>
