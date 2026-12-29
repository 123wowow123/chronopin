import { createHash } from 'node:crypto';

type Scope = {
  signedIn: boolean;
  favorites: boolean;
  nearby: boolean;
  relativeWindow: boolean;
};

export function sharedPage(scope: Scope) {
  return !scope.signedIn && !scope.favorites && !scope.nearby && !scope.relativeWindow;
}

// Only the local private service receives requests. Never forward browser
// headers. A missing/unhealthy service leaves the original handler in charge.
async function sidecar(path: string, method = 'GET', body?: string) {
  const base = process.env.TIMELINE_CACHE_URL;
  if (!base) return null;
  try {
    const result = await fetch(base + path, {
      method, body, cache: 'no-store', redirect: 'error', signal: AbortSignal.timeout(100),
    });
    return { status: result.status, epoch: result.headers.get('x-generation'), text: await result.text() };
  } catch {
    return null;
  }
}

export function invalidatePublicPages() {
  void sidecar('/invalidate', 'POST');
}

export async function publicPage(parts: unknown[], load: () => Promise<Response>): Promise<Response> {
  if (!process.env.TIMELINE_CACHE_URL) return load();
  const key = createHash('sha256').update(JSON.stringify(['v1', ...parts])).digest('hex');
  const cached = await sidecar('/page/' + key);
  if (cached?.status === 200) {
    // The envelope contains just two pagination headers and the original
    // JSON bytes, avoiding parse/stringify of every pin on cache hits.
    const split = cached.text.indexOf('\n');
    try {
      const headers = new Headers(JSON.parse(cached.text.slice(0, split)));
      headers.set('X-Timeline-Cache', 'HIT');
      return new Response(cached.text.slice(split + 1), { headers });
    } catch {
      return load();
    }
  }
  const result = await load();
  if (cached?.status !== 404 || !cached.epoch || result.status !== 200 || result.headers.has('set-cookie')) return result;
  const headers = ['content-type', 'link', 'x-range-count']
    .filter((name) => result.headers.has(name))
    .map((name) => [name, result.headers.get(name)]);
  const value = JSON.stringify(headers) + '\n' + await result.clone().text();
  if (Buffer.byteLength(value) <= 2 * 1024 * 1024) {
    const saved = await sidecar('/page/' + cached.epoch + '/' + key, 'PUT', value);
    if (saved?.status === 204) result.headers.set('X-Timeline-Cache', 'MISS');
  }
  return result;
}
