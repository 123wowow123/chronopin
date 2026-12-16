import type { NextRequest } from 'next/server';
import { cleanOutlook, outlookProblem, type CleanOutlook, type OutlookInput } from '@/lib/stockOutlook';
import { requireRole } from '@/server/auth';
import { HttpError, json, readJson, route } from '@/server/http';
import { localOutlookEvidence, verifyEvidencePins } from '@/server/jobs/stockOutlook';
import { saveStockOutlook } from '@/server/model/stockOutlook';

// Saves the week's top bullish and bearish stock: { picks: [{ side, symbol,
// name, weekOf, rationale, evidence: [{ pinId, title }] }] }. The news job's
// stockOutlook task, to production. Admin only; each side is replaced.
export const POST = route(async (request: NextRequest) => {
  await requireRole('admin', request);
  const body = await readJson<{ picks?: OutlookInput[] }>(request);
  if (!Array.isArray(body.picks) || !body.picks.length) throw new HttpError(400, '', { message: 'picks is required.' });
  const clean = body.picks.map(cleanOutlook);
  const bad = clean.find((c): c is { error: string } => 'error' in c);
  if (bad) throw new HttpError(400, '', { message: bad.error });
  const problem = outlookProblem(clean as CleanOutlook[]);
  if (problem) throw new HttpError(400, '', { message: problem });
  // Every cited pin must exist here; titles are the pins' own.
  const picks = await verifyEvidencePins(clean as CleanOutlook[]).catch((err: Error) => {
    throw new HttpError(400, '', { message: err.message });
  });
  await saveStockOutlook(picks);
  return json({ saved: picks.length }, 201);
});

// The evidence the stockOutlook task weighs, from this server's own pins and
// Nasdaq prices: the news job reads it from production so a stale local
// database cannot feed the pick. Admin only.
export const GET = route(async (request: NextRequest) => {
  await requireRole('admin', request);
  return json(await localOutlookEvidence());
});
