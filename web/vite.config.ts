import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    // Keep font and asset URLs on this origin; the server's CSP only allows 'self' for fonts.
    assetsInlineLimit: 0,
  },
});
