import type { NextRequest } from 'next/server';
import { requireUser } from '@/server/auth';
import { requireVerifiedEmail } from '@/server/emailVerification';
import { HttpError, json, readJson, route } from '@/server/http';
import config from '@/server/config';
import Medium from '@/server/model/medium';
import { parseSafePublicUrl } from '@/server/util/safeUrl';

// Editor.js "image by URL": downloads, stores a thumb and a Medium row.
export const POST = route(async (request: NextRequest) => {
  requireVerifiedEmail(await requireUser(request));
  const { url } = await readJson(request);
  if (typeof url !== 'string' || !url.trim()) {
    throw new HttpError(400, 'missing url');
  }
  const safeUrl = parseSafePublicUrl(url).toString();
  const medium = await Medium.createAndSaveToCDN(safeUrl);
  return json({ success: 1, file: { url: config.thumbUrlPrefix + medium.thumbName } });
});
