// Run after both forecast saves to check the public Trades data against this run.
import '../env';
import * as db from '@/server/db';
import JobRun from '@/server/model/jobRun';
import { getStockOutlook } from '@/server/model/stockOutlook';
import { weekForecasts } from '@/server/model/stockWeekForecast';
import { prodBase } from '@/server/jobs/pinApi';
import type { OutlookPick } from '@/lib/stockOutlook';

type PublicPick = OutlookPick & { week: { updatedAt: string | null; predicted: number | null; latestPredicted: number | null } };

async function check() {
  const run = await JobRun.get(Number(process.argv[2]));
  if (!run?.tasks.includes('stockOutlook')) throw new Error('Pass the news run ID');
  const start = +new Date(run.utcStartedDateTime);
  const end = run.utcFinishedDateTime ? +new Date(run.utcFinishedDateTime) : Date.now();
  const fresh = (time: string | null) => time && Date.parse(time) >= start && Date.parse(time) <= end;
  const base = prodBase() ?? process.env.JOBS_API_BASE ?? 'http://127.0.0.1:3000';
  const response = await fetch(`${base}/api/trades/outlook?run=${run.id}&at=${Date.now()}`, { cache: 'no-store', signal: AbortSignal.timeout(30000) });
  if (!response.ok) throw new Error(`Outlook read failed (HTTP ${response.status})`);
  const { picks } = await response.json() as { picks: PublicPick[] };
  const local = await getStockOutlook();
  if (picks.length !== 2 || picks[0].symbol === picks[1].symbol || picks[0].weekOf !== picks[1].weekOf) throw new Error('Expected two distinct picks for one week');
  for (const side of ['bullish', 'bearish']) {
    const p = picks.find((item) => item.side === side);
    const saved = local.find((item) => item.side === side);
    if (!p || !saved || p.symbol !== saved.symbol || p.weekOf !== saved.weekOf || p.rationale !== saved.rationale || !fresh(p.generatedAt) || !fresh(saved.generatedAt)) {
      throw new Error(`Stale or mismatched ${side} outlook`);
    }
    const [f] = await weekForecasts(p.weekOf, [p.symbol]);
    const latest = p.week?.latestPredicted ?? p.week?.predicted;
    if (!f || !fresh(f.updatedAt) || !fresh(p.week?.updatedAt) || latest == null || latest !== (f.latestPredictedPct ?? f.predictedPct)) {
      throw new Error(`Stale or mismatched forecast for ${p.symbol}`);
    }
    console.log(side, p.symbol, p.weekOf, latest + '%', p.generatedAt, p.week.updatedAt);
  }
}

check().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
}).finally(() => db.closeConnection());
