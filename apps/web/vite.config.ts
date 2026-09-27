// SPDX-License-Identifier: AGPL-3.0-only
/// <reference types="vitest/config" />
import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// In development the UI talks to a locally running genomedock-server.
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    proxy: {
      '/api': { target: 'http://127.0.0.1:17878', changeOrigin: false },
      '/health': { target: 'http://127.0.0.1:17878' },
    },
  },
  build: {
    target: 'es2021',
    chunkSizeWarningLimit: 900,
  },
  test: {
    environment: 'jsdom',
  },
})
