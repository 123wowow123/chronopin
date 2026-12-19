import type { NextRequest } from 'next/server';
import { getUser } from '@/server/auth';
import { HttpError, json, route } from '@/server/http';
import { cachedLocalizedMapPins, cachedMapPins } from '@/server/services/mapPins';
import { resolveCreatedSince } from '@/server/util/createdFilter';
import { resolveNear } from '@/server/util/nearFilter';
import { requestTimeZone } from '@/server/viewer';
import { requestLocale } from '@/lib/i18n/request';
import { restaurantSpecialMap } from '@/server/services/restaurantSpecialMap';

// Every located pin the map should plot, in one answer.
// GET /api/pins/map?from=ISO&to=ISO&created_within=1w
// GET /api/pins/map?q=iphone company:Apple&f=watch&from=ISO&to=ISO
// from/to bound when the pins start; either may be left out for unbounded.
// The browser resolves them from its own sliders so the boundaries match the
// "now" it plots against.
export const GET = route(async (request: NextRequest) => {
  const params = request.nextUrl.searchParams;
  const specials = params.get('specials');
  if (specials !== null) {
    let ids: unknown;
    try { ids = JSON.parse(specials); } catch { throw new HttpError(400, 'Invalid specials list'); }
    if (!Array.isArray(ids) || ids.length > 200 || !ids.every((id) => typeof id === 'string')) throw new HttpError(400, 'Invalid specials list');
    return json({ pins: await restaurantSpecialMap(ids) }, 200, { 'Cache-Control': 'no-store' });
  }
  const user = await getUser(request);
  const onlyWatched = params.get('f')?.toLowerCase() === 'watch';
  const mapQuery = {
    from: instant(params.get('from'), 'from'),
    to: instant(params.get('to'), 'to'),
    createdSince: resolveCreatedSince({ created_since: params.get('created_since'), created_within: params.get('created_within') }),
    q: params.get('q') || '',
    onlyWatched: onlyWatched && !!user,
    userId: user?.id ?? null,
    timeZone: requestTimeZone(request),
    restaurantsOnly: params.get('show') === 'restaurants',
    near: resolveNear({ near: params.get('near'), within: '100mi' }),
  };
  // ?count=1: only how many, for the map's layer toggle to know a layer is empty.
  if (params.get('count') === '1') {
    const pins = await cachedMapPins(mapQuery);
    return json({ count: pins.length });
  }
  return json({ pins: await cachedLocalizedMapPins(mapQuery, requestLocale(request)) });
});

function instant(value: string | null, name: string) {
  if (!value) {
    return null;
  }
  const date = new Date(value);
  if (isNaN(date.getTime())) {
    throw new HttpError(400, `${name} is not a date: '${value}'`);
  }
  return date;
}
