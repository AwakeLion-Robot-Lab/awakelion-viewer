import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

export default defineConfig({
  plugins: [vue()],
  server: {
    proxy: {
      '/ws': {
        target: process.env.VITE_WS_PROXY_TARGET || 'ws://127.0.0.1:1234',
        ws: true
      }
    }
  }
})
