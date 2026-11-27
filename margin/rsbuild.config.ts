import { defineConfig } from '@rsbuild/core';
import { pluginReact } from '@rsbuild/plugin-react';

// Development only: bundle modules to avoid serial network round trips through
// remote preview portals. Production continues to use vite.config.ts unchanged.
export default defineConfig({
  plugins: [pluginReact()],
  source: { entry: { index: './src/main.tsx' } },
  html: { title: 'heffatron2000', meta: { 'theme-color': '#171817' } },
  server: { host: '0.0.0.0', port: 1420, strictPort: true },
});
