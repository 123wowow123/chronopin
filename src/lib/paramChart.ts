// Model size against release date, the chart under the Capabilities one on an AI
// model pin's side panel. The sizes come from the IKP study
// (https://01.me/research/ikp/): the published parameter count for an
// open-weights model, and for a closed one an estimate inverted from how much
// obscure fact it recalls, with a wide 90% interval. Read on view
// (src/server/paramChart.ts), never stored; this file is the shape the API
// answers with and the number format.

export type ParamPoint = {
  key: string;
  name: string;
  organization: string | null;
  // Parameters in billions.
  params: number;
  // 90% prediction interval of an estimate; null for a published count.
  low: number | null;
  high: number | null;
  // Release date, YYYY-MM-DD.
  date: string;
  // A published count (open weights), drawn hollow. False: an estimate.
  open: boolean;
  // In the same thread (model line) as the pin being read: drawn red.
  thread?: boolean;
  // The pin that announced this model, when the site has one.
  pinId?: number;
  href?: string;
};

export type ParamChartData = {
  points: ParamPoint[];
  // The key of the pin's own model; null when the study has no size for it.
  pinned: string | null;
  // Other models the same pin names (a two-model release).
  also?: string[];
};

// Bump with any change to what the route sends (the response is cached for an hour).
export const PARAM_CHART_VERSION = 1;

export async function loadParamChart(pinId: number): Promise<ParamChartData | null> {
  try {
    const response = await fetch(`/api/pins/${pinId}/param-chart?v=${PARAM_CHART_VERSION}`);
    if (response.status !== 200) return null;
    return (await response.json()) as ParamChartData;
  } catch {
    return null;
  }
}

// The least-squares line of log10(parameters) on release date over `points`, as
// its sizes at the first and last date: an exponential trend on the log axis.
// `spread` is the factor one standard deviation of the residuals lies above or
// below the line (the chart's band). Null under two release days.
export function paramTrend(points: Pick<ParamPoint, 'date' | 'params'>[]): { from: string; to: string; start: number; end: number; spread: number } | null {
  const xs = points.map((p) => Date.parse(p.date));
  const ys = points.map((p) => Math.log10(p.params));
  const mean = (v: number[]) => v.reduce((a, b) => a + b, 0) / v.length;
  const mx = mean(xs);
  const my = mean(ys);
  const sxx = xs.reduce((a, x) => a + (x - mx) ** 2, 0);
  if (!sxx) return null;
  const slope = xs.reduce((a, x, i) => a + (x - mx) * (ys[i] - my), 0) / sxx;
  const at = (x: number) => 10 ** (my + slope * (x - mx));
  const sd = Math.sqrt(mean(xs.map((x, i) => (ys[i] - Math.log10(at(x))) ** 2)));
  const days = points.map((p) => p.date).sort();
  const from = days[0];
  const to = days[days.length - 1];
  return { from, to, start: at(Date.parse(from)), end: at(Date.parse(to)), spread: 10 ** sd };
}

// Billions of parameters as "270M", "8B", "540B", "1.6T".
export function showParams(billions: number): string {
  const short = (v: number) => String(Number(v.toPrecision(2)));
  if (billions >= 1000) return `${short(billions / 1000)}T`;
  if (billions >= 1) return `${billions >= 100 ? Math.round(billions / 10) * 10 : short(billions)}B`;
  return `${Math.round(billions * 1000)}M`;
}
