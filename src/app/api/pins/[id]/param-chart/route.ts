import type { NextRequest } from 'next/server';
import { intParam, json, noContent, route } from '@/server/http';
import { isVideoModelTitle } from '@/lib/modelSeries';
import Pin from '@/server/model/pin';
import { buildPinModelChart, cachedModelUniverse, modelPinIndex } from '@/server/modelChart';
import { cachedEciScores } from '@/server/eciChart';
import { buildParamChart, cachedModelSizes } from '@/server/paramChart';

// Model size against release date, from the IKP study. Shown on the pins that
// get the cost/quality chart: 204 where that one has nothing.
export const GET = route(async (_request: NextRequest, ctx: RouteContext<'/api/pins/[id]/param-chart'>) => {
  const id = intParam((await ctx.params).id);
  const { pin } = await Pin.queryById(id);
  if (!pin) return new Response(null, { status: 404 });
  // The study measures language models; a video model's pin gets no chart.
  if (pin.tags?.some((t: { name: string }) => t.name === 'Video Generation') || isVideoModelTitle(pin.title)) return noContent();
  const [models, universe, eci, pins] = await Promise.all([cachedModelSizes(), cachedModelUniverse(), cachedEciScores(), modelPinIndex()]);
  if (!models || !universe) return new Response(null, { status: 502 });
  const isAi = !!pin.categories?.includes('AI') || !!pin.tags?.some((t: { name: string }) => t.name === 'AI Models');
  const { title, utcStartDateTime, productName } = pin;
  if (!buildPinModelChart(universe, pins, { id, title, utcStartDateTime, productName, isAi })) return noContent();
  const dates = new Map(universe.released);
  const names = new Map([...universe.unscored, ...universe.unpriced, ...universe.points].map((p) => [p.key, p.name]));
  for (const p of eci ?? []) {
    dates.set(p.key, p.date);
    names.set(p.key, p.name);
  }
  const day = new Date(pin.utcStartDateTime).toISOString().slice(0, 10);
  const chart = buildParamChart(models, dates, pin.title, pins, id, day, names);
  if (!chart.points.length) return noContent();
  return json(chart, 200, { 'Cache-Control': 'public, max-age=3600' });
});
