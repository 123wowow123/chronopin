// Who is making a request. The session is a JWT (HS256, { id, role, ph }) in
// the `token` cookie - the same token the Express app issued, so people stay
// signed in across the switch. An Authorization: Bearer header also works,
// for scripts and API testing.

import { createHmac } from 'node:crypto';
import { jwtVerify, SignJWT } from 'jose';
import { cookies } from 'next/headers';
import config from './config';
import User from './model/user';
import { HttpError } from './util/httpError';

export const TOKEN_COOKIE = 'token';
const TOKEN_TTL_SECONDS = 60 * 60 * 5;
const MAX_REVOKED_ENTRIES = 10_000;

const secret = new TextEncoder().encode(config.secrets.session);

function passwordFingerprint(passwordHash: string | null | undefined): string {
  return createHmac('sha256', config.secrets.session)
    .update(passwordHash || 'no-password')
    .digest('hex')
    .slice(0, 16);
}

function passwordChangedMap(): Map<number, number> {
  const g = globalThis as unknown as { __chronopinPwdChangedAt?: Map<number, number> };
  return (g.__chronopinPwdChangedAt ??= new Map<number, number>());
}

export function notePasswordChanged(userId: number): void {
  const map = passwordChangedMap();
  map.delete(userId);
  map.set(userId, Math.floor(Date.now() / 1000));
  if (map.size > MAX_REVOKED_ENTRIES) {
    map.delete(map.keys().next().value!);
  }
}

export async function signToken(id: number, role?: string, passwordHash?: string | null): Promise<string> {
  const payload: Record<string, unknown> = { id };
  if (role) {
    payload.role = role;
  }
  if (passwordHash !== undefined) {
    payload.ph = passwordFingerprint(passwordHash);
  }
  return new SignJWT(payload)
    .setProtectedHeader({ alg: 'HS256', typ: 'JWT' })
    .setIssuedAt()
    .setExpirationTime(`${TOKEN_TTL_SECONDS}s`)
    .sign(secret);
}

// The cookie options for a session token. httpOnly: the browser code never
// needs to read it now that pages render on the server.
export function tokenCookie(token: string) {
  return {
    name: TOKEN_COOKIE,
    value: token,
    httpOnly: true,
    sameSite: 'lax' as const,
    secure: process.env.NODE_ENV === 'production',
    path: '/',
    maxAge: TOKEN_TTL_SECONDS,
  };
}

async function tokenFrom(request?: Request): Promise<string | undefined> {
  if (request) {
    const authorization = request.headers.get('authorization');
    if (authorization?.startsWith('Bearer ') && authorization.length > 'Bearer '.length) {
      return authorization.slice('Bearer '.length);
    }
  }
  return (await cookies()).get(TOKEN_COOKIE)?.value;
}

async function verify(token: string): Promise<{ id: number; ph?: string; iat?: number } | null> {
  try {
    const { payload } = await jwtVerify(token, secret, { algorithms: ['HS256'] });
    const id = Number(payload.id);
    if (!Number.isInteger(id)) return null;
    return {
      id,
      ph: typeof payload.ph === 'string' ? payload.ph : undefined,
      iat: typeof payload.iat === 'number' ? payload.iat : undefined,
    };
  } catch {
    return null;
  }
}

// Who a session token (the cookie's value) is - its user id and whether it
// carries the admin role - read from the token alone, with no database lookup,
// for the proxy. A role changed since the token was issued shows up when it
// expires. Null for no token or one that does not verify.
export async function sessionOf(token: string | undefined): Promise<{ id: number; admin: boolean } | null> {
  if (!token) return null;
  try {
    const { payload } = await jwtVerify(token, secret, { algorithms: ['HS256'] });
    const id = Number(payload.id);
    if (!Number.isInteger(id)) return null;
    const changedAt = passwordChangedMap().get(id);
    if (changedAt != null && (typeof payload.iat !== 'number' || payload.iat < changedAt)) {
      return null;
    }
    return { id, admin: payload.role === 'admin' };
  } catch {
    return null;
  }
}

// The signed-in user, or null. A token that fails to verify counts as
// signed out rather than an error, so an expired cookie never breaks a page.
export async function getUser(request?: Request): Promise<User | null> {
  const token = await tokenFrom(request);
  if (!token) {
    return null;
  }
  const claims = await verify(token);
  if (!claims) {
    return null;
  }
  const { user } = await User.getById(claims.id);
  if (!user) {
    return null;
  }
  if (claims.ph !== undefined) {
    if (claims.ph !== passwordFingerprint(user.password)) return null;
  } else {
    const changedAt = passwordChangedMap().get(user.id);
    if (changedAt != null && (claims.iat == null || claims.iat < changedAt)) return null;
  }
  return user;
}

// The signed-in user, or a 401.
export async function requireUser(request?: Request): Promise<User> {
  const user = await getUser(request);
  if (!user) {
    throw new HttpError(401, 'Unauthorized');
  }
  return user;
}

// The signed-in user when their role is at least roleRequired, else 401/403.
export async function requireRole(roleRequired: string, request?: Request): Promise<User> {
  const user = await requireUser(request);
  if (config.userRoles.indexOf(user.role as never) < config.userRoles.indexOf(roleRequired as never)) {
    throw new HttpError(403, 'Forbidden');
  }
  return user;
}

export function isAdmin(user: { role?: string } | null | undefined): boolean {
  return user?.role === 'admin';
}
