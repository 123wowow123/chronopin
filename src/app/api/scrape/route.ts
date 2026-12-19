import type { NextRequest } from 'next/server';
import { requireUser } from '@/server/auth';
import { requireVerifiedEmail } from '@/server/emailVerification';
import { NOTE_MAX } from '@/server/extract';
import { HttpError, json, readJson, route } from '@/server/http';
import { scrape } from '@/server/scrape';
import { parseSafePublicUrl, redactUrlSecrets } from '@/server/util/safeUrl';

// A draft pin read from a web page, tweet or video. GET /api/scrape?url=...
// or, with what the person pinning it says about it (which event, what
// matters), POST /api/scrape {url, note}.
// The reference search alone can take a few minutes (src/server/extract/references.ts).
export const maxDuration = 360;

export const GET = route(async (request: NextRequest) => {
  requireVerifiedEmail(await requireUser(request));
  const rawUrl = request.nextUrl.searchParams.get('url');
  if (!rawUrl) {
    throw new HttpError(400, 'url is required');
  }
  const url = parseSafePublicUrl(rawUrl).toString();
  try {
    return json(await scrape(url));
  } catch (err) {
    if (err instanceof HttpError) throw err;
    return json({ err: err instanceof Error ? redactUrlSecrets(err.message) : 'Scrape failed' }, 500);
  }
});

export const POST = route(async (request: NextRequest) => {
  // The quick pin form's first step: refused before it spends a model call.
  requireVerifiedEmail(await requireUser(request));
  const { url: rawUrl, note } = await readJson(request);
  if (typeof rawUrl !== 'string') {
    throw new HttpError(400, 'url must be an http(s) link');
  }
  const url = parseSafePublicUrl(rawUrl).toString();
  if (note != null && (typeof note !== 'string' || note.length > NOTE_MAX)) {
    throw new HttpError(400, `note must be text of at most ${NOTE_MAX} characters`);
  }
  try {
    return json(await scrape(url, { note: note?.trim() || undefined }));
  } catch (err) {
    if (err instanceof HttpError) throw err;
    return json({ err: err instanceof Error ? redactUrlSecrets(err.message) : 'Scrape failed' }, 500);
  }
});
