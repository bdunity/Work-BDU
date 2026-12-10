import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

// En local, /v1 se redirige a la API (bdu-api) en el puerto 8080.
export default defineConfig({
  plugins: [react()],
  server: {
    proxy: {
      '/v1': process.env.API_URL ?? 'http://localhost:8080',
      '/config': process.env.API_URL ?? 'http://localhost:8080',
    },
  },
})
