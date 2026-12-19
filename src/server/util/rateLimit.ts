// Bounded in-memory token-bucket rate limiter for authentication and write
// endpoints (/auth/local, POST /api/users, PUT /api/users/[id]/password,
// POST /api/pins/[id]/references, /api/scrape, /upload/*).

import { HttpError } from './httpError';

type Bucket = { tokens: number; at: number };

const MAX_BUCKETS = 20_000;

function store(): Map<string, Bucket> {
  const g = globalThis as unknown as { __chronopinWriteLimits?: Map<string, Bucket> };
  return (g.__chronopinWriteLimits ??= new Map<string, Bucket>());
}

// Consumes 1 token from `key`'s bucket (capacity `burst`, refilling `burst`
// tokens over `windowMs`). Returns null when allowed, or retry-after seconds.
export function consumeRateLimit(
  key: string,
  { burst, windowMs, now = Date.now() }: { burst: number; windowMs: number; now?: number },
): number | null {
  const buckets = store();
  const perMs = burst / windowMs;
  const existing = buckets.get(key);
  const bucket: Bucket = existing
    ? { tokens: Math.min(burst, existing.tokens + Math.max(0, now - existing.at) * perMs), at: now }
    : { tokens: burst, at: now };
  buckets.delete(key);
  buckets.set(key, bucket);
  if (buckets.size > MAX_BUCKETS) {
    buckets.delete(buckets.keys().next().value!);
  }
  if (bucket.tokens >= 1) {
    bucket.tokens -= 1;
    return null;
  }
  return Math.max(1, Math.ceil((1 - bucket.tokens) / perMs / 1000));
}

export function enforceRateLimit(
  key: string,
  opts: { burst: number; windowMs: number; message?: string },
): void {
  const wait = consumeRateLimit(key, opts);
  if (wait != null) {
    throw new HttpError(429, opts.message ?? `Too many requests. Please wait ${wait}s and try again.`);
  }
}
