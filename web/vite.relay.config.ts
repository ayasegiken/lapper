// 中継のプログラム（Cloudflare Workers。`relay/worker.ts`）を、画面のファイルと同じ dist/ の relay/worker.js にまとめる。
// lapper は、これを画面のファイルと一緒に埋め込み、運営の画面から Cloudflare に置く（アセットには入れない）。
import { defineConfig } from 'vite'

export default defineConfig({
  build: {
    outDir: 'dist/relay',
    // 先に作った画面のファイルを消さない
    emptyOutDir: false,
    target: 'es2022',
    minify: false,
    lib: {
      entry: 'relay/worker.ts',
      formats: ['es'],
      fileName: () => 'worker.js',
    },
  },
})
