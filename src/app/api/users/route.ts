import _ from 'lodash';
import { cookies } from 'next/headers';
import type { NextRequest } from 'next/server';
import { birthdayMessage, birthdayProblem } from '@/lib/birthday';
import { normalizePhone, phoneMessage, phoneProblem } from '@/lib/phone';
import { requireRole, signToken, tokenCookie } from '@/server/auth';
import { sendVerificationEmailInBackground } from '@/server/emailVerification';
import { clientIp, json, readJson, route } from '@/server/http';
import User, { pickUserProps, takenBody, takenField, Users } from '@/server/model/user';
import { enforceRateLimit } from '@/server/util/rateLimit';

// Every user (admin only).
export const GET = route(async (request: NextRequest) => {
  await requireRole('admin', request);
  return json(await Users.getAll(pickUserProps));
});

// Sign up with email and password. Signs the new user in.
export const POST = route(async (request: NextRequest) => {
  const ip = clientIp(request);
  if (ip) {
    enforceRateLimit(`signup:ip:${ip}`, { burst: 15, windowMs: 60 * 60 * 1000 });
  }
  // Only what the sign-up form asks for. The Express route took the whole
  // body, so a request could also set an id, social ids or a salt.
  const body = _.pick(await readJson(request), ['userName', 'firstName', 'lastName', 'birthday', 'phone', 'email', 'password']);

  if (typeof body.email !== 'string' || body.email.length > 254 || !/^\S+@\S+\.\S+$/.test(body.email.trim())) {
    return json({ code: 'email.invalid', message: 'A valid email address is required.' }, 422);
  }
  body.email = body.email.trim();
  if (typeof body.password !== 'string' || body.password.length < 3 || body.password.length > 256) {
    return json({ code: 'password.invalid', message: 'Password must be between 3 and 256 characters.' }, 422);
  }
  if (typeof body.userName !== 'string' || !body.userName.trim()) {
    return json({ code: 'userName.required', message: 'A user handle is required.' }, 422);
  }

  // Optional, so only a birthday that was given has to make sense. The column
  // would refuse a stray string anyway, with a raw database error.
  const badBirthday = birthdayProblem(body.birthday);
  if (badBirthday) return json({ code: `birthday.${badBirthday}`, message: birthdayMessage(badBirthday) }, 422);
  const badPhone = phoneProblem(body.phone);
  if (badPhone) return json({ code: `phone.${badPhone}`, message: phoneMessage() }, 422);
  body.phone = normalizePhone(body.phone);

  const user = new User(body);
  user.provider = 'local';
  user.role = 'user';

  try {
    await user.save();
  } catch (err) {
    const taken = takenField(err);
    if (taken) return json(takenBody(taken), 409);
    return json({ message: err instanceof Error ? err.message : 'Unable to create account.' }, 422);
  }

  // Signed in straight away; posting waits for the link in this email.
  sendVerificationEmailInBackground(user, request);

  const token = await signToken(user.id, user.role, user.password ?? null);
  (await cookies()).set(tokenCookie(token));
  return json({ token });
});
