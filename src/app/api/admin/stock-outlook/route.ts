import type { NextRequest } from 'next/server';
import { cleanOutlook, outlookProblem, type CleanOutlook, type OutlookInput } from '@/lib/stockOutlook';
import { requireRole } from '@/server/auth';
import { HttpError, json, readJson, route } from '@/server/http';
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
  await saveStockOutlook(clean as CleanOutlook[]);
  return json({ saved: clean.length }, 201);
});
