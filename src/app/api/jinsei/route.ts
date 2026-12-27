import { createHash, randomUUID } from 'node:crypto';
import { NextRequest, NextResponse } from 'next/server';
import { getUser } from '@/server/auth';
import { query } from '@/server/db';
import { HttpError, readJson, route } from '@/server/http';
import { replay, ticks } from '../../../../public/jinsei/physics.mjs';

const utcDay = "(now() AT TIME ZONE 'UTC')::date";
const cookie = 'jinsei-guest';

async function board() {
  const leaders = await query(`
    SELECT u."userName", s."score"
    FROM "JinseiScore" s LEFT JOIN "User" u ON u."id" = s."userId"
    WHERE s."day" = ${utcDay} AND u."utcDeletedDateTime" IS NULL
    ORDER BY s."score" DESC, s."achievedAt", s."player" LIMIT 3
  `);
  return NextResponse.json({ leaders }, { headers: { 'Cache-Control': 'no-store' } });
}

export const GET = route(async () => board());

export const POST = route(async (request: NextRequest) => {
  if (Number(request.headers.get('content-length')) > 4096) throw new HttpError(413, 'Flight too large');
  const body = await readJson(request);
  const controls = body?.controls;
  if (typeof controls !== 'string' || controls.length !== ticks || /[^01]/.test(controls)) {
    throw new HttpError(400, 'Invalid flight');
  }
  const user = await getUser(request);
  const guest = request.cookies.get(cookie)?.value || randomUUID();
  const player = user ? 'user:' + user.id : 'guest:' + createHash('sha256').update(guest).digest('hex');
  await query(`
    INSERT INTO "JinseiScore" ("day", "player", "userId", "score")
    VALUES (${utcDay}, $1, $2, $3)
    ON CONFLICT ("day", "player") DO UPDATE
      SET "score" = EXCLUDED."score", "achievedAt" = now()
      WHERE EXCLUDED."score" > "JinseiScore"."score"
  `, [player, user?.id ?? null, replay(controls)]);
  const response = await board();
  if (!user && !request.cookies.get(cookie)?.value) {
    response.cookies.set(cookie, guest, {
      httpOnly: true, sameSite: 'lax', secure: request.nextUrl.protocol === 'https:',
      path: '/api/jinsei', maxAge: 86400 * 2,
    });
  }
  return response;
});
