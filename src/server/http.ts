// Helpers shared by the route handlers in src/app/api and src/app/auth.

import { isIP } from 'node:net';
import { unstable_rethrow } from 'next/navigation';
import type { NextRequest } from 'next/server';
import { siteUrl } from '@/lib/appConfig';
import type BasePins from './model/basePins';
import { HttpError } from './util/httpError';
import log from './util/log';
import { redactUrlSecrets } from './util/safeUrl';

export { HttpError };

const MUTATING_METHODS = new Set(['POST', 'PUT', 'PATCH', 'DELETE']);
const CSRF_EXEMPT_PATHS = new Set([
  '/api/billing/webhook',
  '/api/ebay/account-deletion',
  '/auth/apple/callback',
  '/auth/digest-unsubscribe',
]);

// Verifies browser Origin / Sec-Fetch-Site headers on cookie-authenticated
// state-changing requests to block cross-site and subdomain CSRF.
function verifySameOriginMutation(maybeRequest: unknown): void {
  if (!(maybeRequest instanceof Request)) return;
  if (!MUTATING_METHODS.has(maybeRequest.method.toUpperCase())) return;
  // Bearer-token API callers (CLI scripts, jobs) do not rely on ambient cookies.
  if (maybeRequest.headers.get('authorization')?.startsWith('Bearer ')) return;
  let pathname: string;
  let reqHost: string;
  try {
    const u = new URL(maybeRequest.url);
    pathname = u.pathname;
    reqHost = u.host;
  } catch {
    return;
  }
  if (CSRF_EXEMPT_PATHS.has(pathname)) return;

  const secFetchSite = maybeRequest.headers.get('sec-fetch-site')?.toLowerCase();
  if (secFetchSite === 'cross-site') {
    throw new HttpError(403, 'Cross-origin request blocked');
  }
  const origin = maybeRequest.headers.get('origin');
  if (!origin) return;
  if (origin === 'null') {
    throw new HttpError(403, 'Cross-origin request blocked');
  }
  let originHost: string;
  try {
    originHost = new URL(origin).host;
  } catch {
    throw new HttpError(403, 'Invalid Origin header');
  }
  const canonicalHost = new URL(siteUrl).host;
  const forwardedHost = maybeRequest.headers.get('x-forwarded-host')?.split(',')[0].trim() || maybeRequest.headers.get('host');
  const allowedHosts =
    process.env.NODE_ENV === 'production'
      ? new Set([canonicalHost])
      : new Set([canonicalHost, reqHost, ...(forwardedHost ? [forwardedHost] : [])]);
  if (!allowedHosts.has(originHost)) {
    throw new HttpError(403, 'Cross-origin request blocked');
  }
}

// JSON through JSON.stringify, so the models' toJSON (which drops nulls,
// private fields and password hashes) always applies.
export function json(data: unknown, status = 200, headers?: HeadersInit): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { 'Content-Type': 'application/json; charset=utf-8', ...headers },
  });
}

export function noContent(status = 204): Response {
  return new Response(null, { status });
}

// Wraps a handler so an HttpError becomes its status and message, and
// anything else a 500, instead of Next.js's generic error page.
export function route<Args extends unknown[]>(fn: (...args: Args) => Promise<Response>) {
  return async (...args: Args): Promise<Response> => {
    try {
      verifySameOriginMutation(args[0]);
      return await fn(...args);
    } catch (err) {
      // Next.js signals dynamic rendering, redirects and notFound() by throwing.
      unstable_rethrow(err);
      if (err instanceof HttpError) {
        if (err.body !== undefined) {
          return json(err.body, err.status);
        }
        return new Response(err.message, { status: err.status });
      }
      log.error('route error:', err instanceof Error ? redactUrlSecrets(err.stack || err.message) : err);
      const body =
        process.env.NODE_ENV === 'production'
          ? 'Internal Server Error'
          : err instanceof Error
            ? redactUrlSecrets(err.message)
            : 'Internal Server Error';
      return new Response(body, { status: 500 });
    }
  };
}

// A positive integer route parameter, or a 404 (as Express gave for a pin id
// that matched no pin).
export function intParam(value: string): number {
  const n = Number(value);
  if (!Number.isInteger(n) || n <= 0) {
    throw new HttpError(404, 'Not Found');
  }
  return n;
}

export async function readJson<T = Record<string, any>>(request: Request): Promise<T> {
  const text = await request.text();
  if (!text.trim()) return {} as T;
  const contentType = (request.headers.get('content-type') ?? '').toLowerCase();
  const isFormSubmission =
    contentType.includes('application/x-www-form-urlencoded') || contentType.includes('multipart/form-data');
  const isBrowserRequest = request.headers.has('origin') || request.headers.has('sec-fetch-site');
  if (
    isFormSubmission ||
    (isBrowserRequest && contentType && !contentType.includes('application/json') && !contentType.includes('+json'))
  ) {
    throw new HttpError(415, 'Content-Type must be application/json');
  }
  try {
    return JSON.parse(text) as T;
  } catch {
    throw new HttpError(400, 'Request body is not valid JSON');
  }
}

// The address the request came from, as Caddy saw it (Docker/Caddyfile): it
// sets X-Forwarded-For to the client's address, and were it ever to append
// instead, the last entry is still the one it added. Null in development,
// where nothing sits in front of the app.
export function clientIp(request: NextRequest): string | null {
  const ip = request.headers.get('x-forwarded-for')?.split(',').pop()?.trim() || request.headers.get('x-real-ip')?.trim();
  return ip && isIP(ip) ? ip : null;
}

// The URL this request came in on, as the client sees it. In production,
// always return the canonical siteUrl so forged Host / X-Forwarded-Host
// headers cannot poison auth or billing redirects.
export function publicOrigin(request: NextRequest): string {
  if (process.env.NODE_ENV === 'production') {
    return siteUrl;
  }
  const proto = request.headers.get('x-forwarded-proto')?.split(',')[0].trim() || request.nextUrl.protocol.replace(':', '');
  const host = request.headers.get('x-forwarded-host') || request.headers.get('host') || request.nextUrl.host;
  return `${proto}://${host}`;
}

// RFC 5988 pagination links for a page of the timeline: previous starts
// before its earliest pin, next after its latest. Any active filter rides
// along, since the client hands each link straight back as the next query.
export function paginationLink(
  request: NextRequest,
  pins: BasePins,
  carryParams?: Record<string, string | null | undefined> | null,
): string | undefined {
  const range = pins.minMaxDateTimePin();
  if (!range) {
    return undefined;
  }
  const urlPrefix = publicOrigin(request) + request.nextUrl.pathname;
  const carried = Object.entries(carryParams || {})
    .filter(([, value]) => value !== null && value !== undefined)
    .map(([key, value]) => `&${encodeURIComponent(key)}=${encodeURIComponent(value!)}`)
    .join('');
  const previous = `${urlPrefix}?from_date_time=-${toIso(range.min.utcStartDateTime)}&last_pin_id=${range.min.id}${carried}`;
  const next = `${urlPrefix}?from_date_time=${toIso(range.max.utcStartDateTime)}&last_pin_id=${range.max.id}${carried}`;
  return `<${previous}>; rel="previous", <${next}>; rel="next"`;
}

function toIso(value: Date | string) {
  return new Date(value).toISOString();
}

export function paginationHeaders(link: string | undefined, queryCount: number | undefined): HeadersInit {
  return link ? { Link: link, 'X-Range-Count': String(queryCount ?? '') } : {};
}
