import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';
import tsconfigPaths from 'vite-tsconfig-paths';

export default defineConfig({
  plugins: [tsconfigPaths()],
  resolve: {
    alias: {
      // `server-only` throws unless imported under React's server condition,
      // which Next sets and vitest does not; tests of server code get the
      // empty module Next would.
      'server-only': fileURLToPath(new URL('./node_modules/server-only/empty.js', import.meta.url)),
    },
  },
  test: {
    include: ['src/**/*.test.ts', 'src/**/*.test.tsx', 'scripts/**/*.test.ts'],
    environment: 'node',
    // Some tests do seconds of real work (a century of lunar holidays, a
    // thousand factory profiles) and run several times slower beside the other
    // files, past vitest's 5s default.
    testTimeout: 30_000,
  },
});
