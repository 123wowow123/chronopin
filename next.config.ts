import type { NextConfig } from 'next';

const nextConfig: NextConfig = {
  output: 'standalone',
  // Caddy compresses (Docker/Caddyfile: encode zstd gzip). Next's own gzip
  // costs CPU on the 2-vCPU VM and logged MaxListenersExceededWarning (11
  // drain listeners on a Gzip stream) under streaming responses.
  compress: false,
  reactCompiler: true,
  cacheComponents: true,
  // Keep the existing per-link prefetch behavior for this app.
  partialPrefetching: false,
  // Hide the "N" dev-tools badge; compile and runtime errors still show.
  devIndicators: false,
  // Every page is under src/app/[lang], so a URL no page matches gets
  // src/app/global-not-found.tsx rather than a layout's not-found.
  experimental: {
    globalNotFound: true,
    // Turbopack's persistent dev cache (.next/dev/cache/turbopack) has no
    // size cap and grew to 8GB+ over a few weeks of `next dev`; disabled so
    // it never fills the disk again (costs a slightly slower cold start).
    turbopackFileSystemCacheForDev: false,
  },
  // Let phones on the home Wi-Fi load dev assets and HMR (http://192.168.x.x:3000).
  allowedDevOrigins: ['192.168.*.*'],

  // Native or heavyweight server dependencies stay as plain Node requires
  // instead of being bundled.
  serverExternalPackages: [
    'pg',
    'playwright-core',
    'jimp',
    'mmdb-lib',
    'web-push',
    'date-holidays',
    '@azure/storage-blob',
    '@aws-sdk/client-s3',
    '@aws-sdk/client-sns',
    '@anthropic-ai/sdk',
  ],

  // Keep the ESM entry for the image smoke test and Playwright's dynamic browser manifest.
  outputFileTracingIncludes: {
    '/api/scrape': ['./node_modules/playwright-core/index.mjs', './node_modules/playwright-core/browsers.json'],
  },

  images: {
    // Local development serves thumbnails from Azurite on 127.0.0.1, which the
    // optimizer refuses by default. ALLOW_LOCAL_IMAGES=1 opts a local
    // production build in too; never set it in a deployment.
    dangerouslyAllowLocalIP: process.env.NODE_ENV !== 'production' || process.env.ALLOW_LOCAL_IMAGES === '1',
    remotePatterns: [
      // Production thumbnails and uploads (Cloudflare CDN + Azure Blob fallback).
      { protocol: 'https', hostname: 'img.chronopin.com' },
      { protocol: 'https', hostname: 'chronopin.blob.core.windows.net' },
      // Local Azurite emulator (see Docker/docker-compose.dev.yml).
      { protocol: 'http', hostname: '127.0.0.1', port: '10000' },
      // The same emulator reached by LAN address when testing on a phone
      // (NEXT_PUBLIC_THUMB_URL_PREFIX=http://<mac-ip>:10000/devstoreaccount1/thumb/).
      { protocol: 'http', hostname: '192.168.*.*', port: '10000' },
      // Unsplash photography used for curated music rankings and articles.
      { protocol: 'https', hostname: 'images.unsplash.com' },
    ],
  },

  // Standalone game pages served from public/.
  async rewrites() {
    return [
      { source: '/jinsei', destination: '/jinsei/index.html' },
      { source: '/apps/pachi-dodgeball', destination: '/apps/pachi-dodgeball/index.html' },
      { source: '/apps/pachi-dodgeball/privacy', destination: '/apps/pachi-dodgeball/privacy.html' },
    ];
  },

  async redirects() {
    return [
      { source: '/pachi-dodgeball/:path*', destination: '/apps/pachi-dodgeball/:path*', permanent: true },
      { source: '/rescue-veggies/:path*', destination: '/apps/rescue-veggies/:path*', permanent: true },
      // The watch page was already disabled in the Angular app; send old links home.
      { source: '/watch', destination: '/', permanent: true },
      // Following and preferences are tabs of the profile, as is the password form.
      { source: '/following', destination: '/profile/following', permanent: true },
      { source: '/preferences', destination: '/profile/preferences', permanent: true },
      { source: '/settings', destination: '/profile/password', permanent: true },
      // The admin dashboard opens on its Views tab. Not permanent: which tab
      // comes first may change.
      { source: '/admin', destination: '/admin/views', permanent: false },
    ];
  },
};

export default nextConfig;
