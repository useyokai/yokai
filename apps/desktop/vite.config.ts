import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  base: './',
  plugins: [svelte(), tailwindcss()],
  build: {
    assetsInlineLimit: 0,
    target: 'es2022',
    manifest: true,
    sourcemap: false,
  },
});
