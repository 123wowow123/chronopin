import { cookies } from 'next/headers';
import type { NextRequest } from 'next/server';
import { TOKEN_COOKIE } from '@/server/auth';
import { publicOrigin } from '@/server/http';
import { afterLoginPath } from '@/lib/authRedirect';

function isSameOriginNavigation(request: NextRequest, expectedOrigin: string): boolean {
  const secFetchSite = request.headers.get('sec-fetch-site')?.toLowerCase();
  if (secFetchSite) {
    return secFetchSite === 'same-origin' || secFetchSite === 'none';
  }
  const referer = request.headers.get('referer');
  if (!referer) return true;
  try {
    return new URL(referer).origin === expectedOrigin;
  } catch {
    return false;
  }
}

// Signs out and goes back where the user was (?referrer=/path, with its query),
// or home. Refuses cross-site GET navigations so a third-party page cannot
// force-sign-out a visitor via `<img src="/logout">` or cross-site redirect.
export async function GET(request: NextRequest) {
  const origin = publicOrigin(request);
  if (isSameOriginNavigation(request, origin)) {
    (await cookies()).delete(TOKEN_COOKIE);
  }
  const target = afterLoginPath(request.nextUrl.searchParams.get('referrer'));
  return Response.redirect(origin + target, 302);
}

export async function POST(request: NextRequest) {
  const origin = publicOrigin(request);
  if (isSameOriginNavigation(request, origin)) {
    (await cookies()).delete(TOKEN_COOKIE);
  }
  const target = afterLoginPath(request.nextUrl.searchParams.get('referrer'));
  return Response.redirect(origin + target, 303);
}
