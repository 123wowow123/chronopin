import { cookies } from 'next/headers';
import type { NextRequest } from 'next/server';
import { signToken, tokenCookie } from '@/server/auth';
import { clientIp, json, readJson, route } from '@/server/http';
import User from '@/server/model/user';
import { enforceRateLimit } from '@/server/util/rateLimit';

// Email and password sign-in. Sets the session cookie and also answers with
// the token, for API clients. `code` names the failure so the login form can
// say it in the page's language; `message` stays English for API clients.
export const POST = route(async (request: NextRequest) => {
  const { email, password } = await readJson(request);
  const normalizedEmail = typeof email === 'string' ? email.trim().toLowerCase().slice(0, 254) : '';
  const rawPassword = typeof password === 'string' ? password : '';

  const ip = clientIp(request);
  if (ip) {
    enforceRateLimit(`login:ip:${ip}`, { burst: 25, windowMs: 15 * 60 * 1000 });
  }
  if (normalizedEmail) {
    enforceRateLimit(`login:email:${normalizedEmail}`, { burst: 15, windowMs: 15 * 60 * 1000 });
  }

  const { user } = await User.getByEmail(normalizedEmail);
  if (!user) {
    await User.dummyAuthenticate(rawPassword);
    return json({ code: 'emailNotRegistered', message: 'This email is not registered.' }, 401);
  }
  if (!(await user.authenticate(rawPassword))) {
    return json({ code: 'wrongPassword', message: 'This password is not correct.' }, 401);
  }
  const token = await signToken(user.id, user.role, user.password ?? null);
  (await cookies()).set(tokenCookie(token));
  return json({ token });
});
