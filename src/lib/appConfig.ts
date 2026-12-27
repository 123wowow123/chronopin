// Settings shared by the server and the browser. Nothing secret belongs here:
// this module is bundled into client code.

export const userRoles = ['guest', 'user', 'admin'] as const;
export type UserRole = (typeof userRoles)[number];

export const searchChoices = [
  { name: 'All', value: undefined },
  { name: 'Watched', value: 'watch' },
] as const;

export const thumbWidth = 400;
export const uploadImageWidth = 1000;

// Development serves thumbs from the local Azurite emulator; the production
// blobs the old default pointed at no longer exist. NEXT_PUBLIC_THUMB_URL_PREFIX
// overrides both, e.g. to test a production build against Azurite.
const AZURE_BLOB_PREFIX = 'https://chronopin.blob.core.windows.net/thumb/';

export const thumbUrlPrefix =
  process.env.NEXT_PUBLIC_THUMB_URL_PREFIX ||
  (process.env.NODE_ENV === 'production'
    ? 'https://img.chronopin.com/thumb/'
    : 'http://127.0.0.1:10000/devstoreaccount1/thumb/');

export const fbAppId = '560731380662615';

export const scrapeType = {
  web: 'web',
  twitter: 'twitter',
  youtube: 'youtube',
} as const;

export const mediumID = {
  image: 1,
  twitter: 2,
  youtube: 3,
} as const;

export const siteName = 'Chronopin';
export const siteUrl = (process.env.NEXT_PUBLIC_SITE_URL || 'https://www.chronopin.com').replace(/\/$/, '');
export const siteDescription =
  'Discover and track upcoming release dates, events, and other important dates.';

// The small copy of a Medium thumb, made for list rows that show it a few dozen
// pixels wide (src/server/image.ts smallThumb; npm run thumbs:small backfills).
export function smallThumbName(thumbName: string): string {
  if (thumbName.startsWith('/') || /^https?:\/\//i.test(thumbName)) return thumbName;
  return `s/${thumbName}`;
}

// Separate landscape rendition: the full thumb remains available on pin details.
export function cardThumbName(thumbName: string): string {
  const prefix = [thumbUrlPrefix, 'https://chronopin.blob.core.windows.net/thumb/'].find((value) => thumbName.startsWith(value));
  if (prefix) return `${prefix}card/v1/${thumbName.slice(prefix.length)}`;
  if (thumbName.startsWith('/') || /^https?:\/\//i.test(thumbName)) return thumbName;
  return `card/v1/${thumbName}`;
}

// A stored picture is either a full URL (a social login's photo) or a blob
// name under the thumb container (an uploaded picture, or a Medium thumb).
export function blobUrl(nameOrUrl: string | null | undefined): string | undefined {
  if (!nameOrUrl) {
    return undefined;
  }
  if (process.env.NODE_ENV === 'production' && nameOrUrl.startsWith(AZURE_BLOB_PREFIX)) {
    return thumbUrlPrefix + nameOrUrl.slice(AZURE_BLOB_PREFIX.length);
  }
  return nameOrUrl.startsWith('/') || /^https?:\/\//i.test(nameOrUrl) ? nameOrUrl : thumbUrlPrefix + nameOrUrl;
}

// Rewrites legacy Azure Blob Storage thumbnail URLs inside nested JSONB
// profiles (restaurant menus, specials, tiles) to the Cloudflare R2 CDN
// prefix in production. No-op in development/test.
export function rewriteBlobUrlsDeep<T>(value: T): T {
  if (process.env.NODE_ENV !== 'production' || value == null) return value;
  if (typeof value === 'string') {
    return (value.startsWith(AZURE_BLOB_PREFIX) ? thumbUrlPrefix + value.slice(AZURE_BLOB_PREFIX.length) : value) as T;
  }
  if (Array.isArray(value)) {
    return value.map((item) => rewriteBlobUrlsDeep(item)) as T;
  }
  if (typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value as Record<string, unknown>)) {
      out[k] = rewriteBlobUrlsDeep(v);
    }
    return out as T;
  }
  return value;
}
