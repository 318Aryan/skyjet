import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

export default defineConfig({
  plugins: [react()],
  server: { port: 5183, strictPort: true, host: '127.0.0.1' },
  // WebView2 is evergreen Chromium.
  build: { target: 'chrome123' },
})
