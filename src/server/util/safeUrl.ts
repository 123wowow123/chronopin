// Outbound URL & SSRF guards for user-triggered fetches, image downloads,
// podcast transcript lookups, and headless Chromium page scrapes.

import dns from 'node:dns/promises';
import { isIP } from 'node:net';
import type { Page } from 'puppeteer';
import { HttpError } from './httpError';

const BLOCKED_HOSTNAMES = new Set([
  'localhost',
  'metadata',
  'metadata.google.internal',
  'instance-data',
]);

const MAX_REDIRECTS = 5;

function ipv4Octets(ip: string): [number, number, number, number] | null {
  const parts = ip.split('.');
  if (parts.length !== 4) return null;
  const nums = parts.map((p) => (/^\d{1,3}$/.test(p) ? Number(p) : NaN));
  if (nums.some((n) => Number.isNaN(n) || n < 0 || n > 255)) return null;
  return nums as [number, number, number, number];
}

function isPrivateOrReservedIpv4(a: number, b: number, c: number, _d: number): boolean {
  if (a === 0) return true; // 0.0.0.0/8 ("this" network)
  if (a === 10) return true; // 10.0.0.0/8 (RFC 1918)
  if (a === 100 && b >= 64 && b <= 127) return true; // 100.64.0.0/10 (CGNAT / Tailscale)
  if (a === 127) return true; // 127.0.0.0/8 (loopback)
  if (a === 169 && b === 254) return true; // 169.254.0.0/16 (link-local & cloud IMDS)
  if (a === 172 && b >= 16 && b <= 31) return true; // 172.16.0.0/12 (RFC 1918 / Docker bridge)
  if (a === 192 && b === 0 && (c === 0 || c === 2)) return true; // 192.0.0.0/24, 192.0.2.0/24
  if (a === 192 && b === 168) return true; // 192.168.0.0/16 (RFC 1918)
  if (a === 198 && (b === 18 || b === 19)) return true; // 198.18.0.0/15 (benchmarking)
  if (a === 198 && b === 51 && c === 100) return true; // 198.51.100.0/24 (TEST-NET-2)
  if (a === 203 && b === 0 && c === 113) return true; // 203.0.113.0/24 (TEST-NET-3)
  if (a >= 224) return true; // 224.0.0.0/4 multicast & 240.0.0.0/4 reserved/broadcast
  return false;
}

// Expands an IPv6 string (already validated by net.isIP or URL parser) into 8
// 16-bit groups so IPv4-mapped/compatible/NAT64/ULA/link-local checks cannot
// be bypassed via compressed or hex forms like `[::ffff:7f00:1]`.
function expandIpv6(raw: string): number[] | null {
  const ip = raw.split('%')[0].toLowerCase();
  let v6 = ip;
  // Convert trailing dotted-quad (e.g. ::ffff:127.0.0.1) to two hex groups.
  const lastColon = v6.lastIndexOf(':');
  if (lastColon !== -1 && v6.includes('.')) {
    const octets = ipv4Octets(v6.slice(lastColon + 1));
    if (!octets) return null;
    const hi = ((octets[0] << 8) | octets[1]).toString(16);
    const lo = ((octets[2] << 8) | octets[3]).toString(16);
    v6 = `${v6.slice(0, lastColon)}:${hi}:${lo}`;
  }
  const halves = v6.split('::');
  if (halves.length > 2) return null;
  const left = halves[0] ? halves[0].split(':') : [];
  const right = halves.length === 2 && halves[1] ? halves[1].split(':') : [];
  const missing = halves.length === 2 ? 8 - (left.length + right.length) : 0;
  if (missing < 0 || (halves.length === 1 && left.length !== 8)) return null;
  const full = [...left, ...Array<string>(missing).fill('0'), ...right];
  if (full.length !== 8) return null;
  const nums = full.map((g) => (/^[0-9a-f]{1,4}$/.test(g) ? parseInt(g, 16) : NaN));
  return nums.some((n) => Number.isNaN(n)) ? null : nums;
}

export function isPrivateOrReservedIp(rawIp: string): boolean {
  const ip = rawIp.trim().replace(/^\[|\]$/g, '').split('%')[0];
  const version = isIP(ip);
  if (version === 4) {
    const octets = ipv4Octets(ip);
    return !octets || isPrivateOrReservedIpv4(...octets);
  }
  if (version === 6) {
    const groups = expandIpv6(ip);
    if (!groups) return true;
    const [g0, g1, g2, g3, g4, g5, g6, g7] = groups;
    const allZeroPrefix = g0 === 0 && g1 === 0 && g2 === 0 && g3 === 0 && g4 === 0;
    // :: (unspecified) and ::1 (loopback)
    if (allZeroPrefix && g5 === 0 && g6 === 0 && (g7 === 0 || g7 === 1)) return true;
    // IPv4-mapped (::ffff:w.x.y.z), IPv4-compatible (::w.x.y.z), or NAT64 (64:ff9b::w.x.y.z)
    const isV4Mapped = allZeroPrefix && (g5 === 0xffff || g5 === 0);
    const isNat64 = g0 === 0x0064 && g1 === 0xff9b && g2 === 0 && g3 === 0 && g4 === 0 && g5 === 0;
    if (isV4Mapped || isNat64) {
      return isPrivateOrReservedIpv4((g6 >> 8) & 0xff, g6 & 0xff, (g7 >> 8) & 0xff, g7 & 0xff);
    }
    if ((g0 & 0xfe00) === 0xfc00) return true; // fc00::/7 Unique Local
    if ((g0 & 0xffc0) === 0xfe80) return true; // fe80::/10 Link-Local
    if ((g0 & 0xff00) === 0xff00) return true; // ff00::/8 Multicast
    if (g0 === 0x2001 && g1 === 0x0db8) return true; // 2001:db8::/32 Documentation
    return false;
  }
  return true;
}

export function isBlockedHostname(rawHost: string): boolean {
  const host = rawHost.trim().toLowerCase().replace(/^\[|\]$/g, '').replace(/\.$/, '');
  if (!host) return true;
  if (isIP(host)) return isPrivateOrReservedIp(host);
  if (BLOCKED_HOSTNAMES.has(host)) return true;
  if (host.endsWith('.localhost') || host.endsWith('.local') || host.endsWith('.internal')) return true;
  // Reject single-label internal hostnames (e.g. Docker Compose peers: faiss, postgres, edgecache, app).
  if (!host.includes('.')) return true;
  return false;
}

// Synchronous syntax, scheme, credential, IP-literal and hostname validation.
export function parseSafePublicUrl(rawUrl: string): URL {
  if (typeof rawUrl !== 'string' || !rawUrl.trim()) {
    throw new HttpError(400, 'url must be an http(s) link');
  }
  let parsed: URL;
  try {
    parsed = new URL(rawUrl.trim());
  } catch {
    throw new HttpError(400, 'url is not valid');
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    throw new HttpError(400, 'url must be an http(s) link');
  }
  if (parsed.username || parsed.password) {
    throw new HttpError(400, 'url must not include credentials');
  }
  const host = parsed.hostname.replace(/^\[|\]$/g, '');
  if (isBlockedHostname(host)) {
    throw new HttpError(400, 'url points to a private or disallowed host');
  }
  return parsed;
}

// Resolves DNS (unless running under a mocked global fetch in unit tests) and
// rejects any hostname that resolves to a private, loopback, or link-local IP.
export async function assertSafeFetchUrl(rawUrl: string): Promise<URL> {
  const parsed = parseSafePublicUrl(rawUrl);
  const host = parsed.hostname.replace(/^\[|\]$/g, '');
  if (isIP(host)) return parsed;
  if ('mock' in globalThis.fetch) return parsed;
  let records: { address: string }[];
  try {
    records = await dns.lookup(host, { all: true, verbatim: true });
  } catch (err) {
    throw new Error(`DNS lookup failed for ${host}: ${(err as Error).message}`, { cause: err });
  }
  if (!records.length || records.some((r) => isPrivateOrReservedIp(r.address))) {
    throw new HttpError(400, 'url resolves to a private or disallowed network address');
  }
  return parsed;
}

const REDIRECT_STATUSES = new Set([301, 302, 303, 307, 308]);

// Fetches a public URL while validating the initial destination and every
// redirect hop against private/reserved networks.
export async function safeFetch(
  rawUrl: string,
  init: RequestInit = {},
  { maxRedirects = MAX_REDIRECTS }: { maxRedirects?: number } = {},
): Promise<Response> {
  let currentUrl = rawUrl;
  let method = (init.method || 'GET').toUpperCase();
  let body = init.body;
  for (let hop = 0; ; hop++) {
    await assertSafeFetchUrl(currentUrl);
    const res = await fetch(currentUrl, { ...init, method, body, redirect: 'manual' });
    if (!REDIRECT_STATUSES.has(res.status)) return res;
    const location = res.headers.get('location');
    await res.body?.cancel().catch(() => undefined);
    if (!location) return res;
    if (hop >= maxRedirects) {
      throw new Error(`Too many redirects fetching ${rawUrl}`);
    }
    currentUrl = new URL(location, currentUrl).toString();
    if (res.status === 303 || ((res.status === 301 || res.status === 302) && method === 'POST')) {
      method = 'GET';
      body = undefined;
    }
  }
}

// Streams a Response body with an upper byte limit so an oversized upstream
// payload cannot exhaust container memory.
export async function readResponseBuffer(res: Response, maxBytes: number): Promise<Buffer> {
  const declared = Number(res.headers.get('content-length'));
  if (Number.isFinite(declared) && declared > maxBytes) {
    await res.body?.cancel().catch(() => undefined);
    throw new Error(`Response content-length (${declared} bytes) exceeds limit of ${maxBytes} bytes`);
  }
  if (!res.body) return Buffer.alloc(0);
  const reader = res.body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (value) {
        total += value.byteLength;
        if (total > maxBytes) {
          await reader.cancel().catch(() => undefined);
          throw new Error(`Response body exceeded limit of ${maxBytes} bytes`);
        }
        chunks.push(value);
      }
    }
  } finally {
    reader.releaseLock();
  }
  return Buffer.concat(chunks, total);
}

// Attaches Puppeteer request interception to block file://, non-HTTP(S) frames,
// Docker peers, cloud IMDS, and private-IP DNS rebinding across all frames and
// subresources.
export async function guardBrowserPage(
  page: Page,
  { stayOnPageUrl }: { stayOnPageUrl?: string } = {},
): Promise<void> {
  const hostSafeCache = new Map<string, Promise<boolean>>();
  const checkHostSafe = (host: string): Promise<boolean> => {
    const clean = host.replace(/^\[|\]$/g, '').toLowerCase();
    if (isBlockedHostname(clean)) return Promise.resolve(false);
    if (isIP(clean)) return Promise.resolve(!isPrivateOrReservedIp(clean));
    let pending = hostSafeCache.get(clean);
    if (!pending) {
      pending = dns
        .lookup(clean, { all: true, verbatim: true })
        .then((records) => records.length > 0 && records.every((r) => !isPrivateOrReservedIp(r.address)))
        .catch(() => false);
      hostSafeCache.set(clean, pending);
    }
    return pending;
  };

  await page.setRequestInterception(true);
  page.on('request', (req) => {
    void (async () => {
      try {
        const reqUrl = req.url();
        const isTopNav = req.isNavigationRequest() && req.frame() === page.mainFrame();
        if (!isTopNav && (/^data:/i.test(reqUrl) || /^blob:/i.test(reqUrl) || reqUrl === 'about:blank')) {
          await req.continue();
          return;
        }
        let parsed: URL;
        try {
          parsed = new URL(reqUrl);
        } catch {
          await req.abort('accessdenied');
          return;
        }
        if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
          await req.abort('accessdenied');
          return;
        }
        if (!(await checkHostSafe(parsed.hostname))) {
          await req.abort('accessdenied');
          return;
        }
        if (
          stayOnPageUrl &&
          isTopNav &&
          reqUrl !== stayOnPageUrl &&
          reqUrl.split('://')[1] !== stayOnPageUrl.split('://')[1]
        ) {
          await req.respond(req.redirectChain().length ? { body: '' } : { status: 204 });
          return;
        }
        await req.continue();
      } catch {
        // Request may already be settled if the page closed mid-flight.
      }
    })();
  });
}

// Redacts query-string API keys and tokens before URLs enter Error messages or
// DB failure logs.
export function redactUrlSecrets(text: string): string {
  return text.replace(
    /([?&](?:api[_-]?key|key|token|access[_-]?token|secret|password|sig|signature)=)[^&\s"'<>]+/gi,
    '$1[REDACTED]',
  );
}
