import type { NextRequest } from 'next/server';
import { getUser } from '@/server/auth';
import { json, route } from '@/server/http';
import Favorite from '@/server/model/favorite';

// How many of the viewer's watched pins start in the next 7 days.
// GET /api/pins/week-ahead?tz=America/Los_Angeles  ->  { watched: 3, pins: [{ id: 42, utcStartDateTime, allDay }] }
// pins are those, soonest first, for the clicks to step through.
export const GET = route(async (request: NextRequest) => {
  const user = await getUser(request);
  if (!user) return json({ watched: 0, pins: [] });
  let timeZone = request.nextUrl.searchParams.get('tz') || 'UTC';
  try {
    new Intl.DateTimeFormat('en', { timeZone });
  } catch {
    timeZone = 'UTC';
  }
  return json(await Favorite.weekAhead(user.id, timeZone));
});
