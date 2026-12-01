<script module>
  // Paths from the zzzUI icon registry. See public/THIRD-PARTY-NOTICES.txt.
  const paths = {
    'arrow-down': 'M10 2h4v11h6l-8 9-8-9h6z',
    'arrow-right': 'M3 10h10V4l9 8-9 8v-6H2z',
  };
</script>

<script lang="ts">
  let { name }: { name: keyof typeof paths } = $props();
</script>

<svg
  viewBox="0 0 24 24"
  fill="currentColor"
  aria-hidden="true"
  focusable="false"
  data-slot="icon"
  data-icon={name}
>
  <path d={paths[name]} />
</svg>

<style>
  svg { display: block; width: 1.25em; height: 1.25em; flex: none; }
</style>
