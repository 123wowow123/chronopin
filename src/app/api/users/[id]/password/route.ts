import { cookies } from 'next/headers';
import type { NextRequest } from 'next/server';
import { notePasswordChanged, requireUser, signToken, tokenCookie } from '@/server/auth';
import { HttpError, json, noContent, readJson, route } from '@/server/http';
import { loadUser } from '@/server/services/users';
import { enforceRateLimit } from '@/server/util/rateLimit';

// Change the signed-in user's password. The :id in the path is ignored; it is
// always the caller's own account.
export const PUT = route(async (request: NextRequest) => {
  const signedIn = await requireUser(request);
  enforceRateLimit(`pwd:${signedIn.id}`, { burst: 10, windowMs: 15 * 60 * 1000 });
  const body = await readJson(request);
  if (typeof body.oldPassword !== 'string' || !body.oldPassword) {
    throw new HttpError(403, 'Forbidden');
  }
  if (typeof body.newPassword !== 'string' || body.newPassword.length < 3 || body.newPassword.length > 256) {
    return json({ message: 'New password must be between 3 and 256 characters.' }, 422);
  }
  const user = await loadUser(signedIn.id);

  if (!(await user.authenticate(body.oldPassword))) {
    throw new HttpError(403, 'Forbidden');
  }
  user.password = body.newPassword;
  try {
    await user.update();
  } catch (err) {
    return json({ message: err instanceof Error ? err.message : 'Unable to update password.' }, 422);
  }
  notePasswordChanged(user.id);
  const token = await signToken(user.id, user.role, user.password ?? null);
  (await cookies()).set(tokenCookie(token));
  return noContent();
});
