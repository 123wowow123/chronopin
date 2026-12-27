import JobRun from '../model/jobRun';
import { refreshComponentPrices } from './componentPrices';
import log from '../util/log';

export const priceSchedule = {
  id: 'componentPrices', times: ['00:00'], timeZone: 'America/Los_Angeles', dayOfMonth: null, dayOfWeek: null,
};

// This task is mechanical. Keep its own slot so a disabled news driver or
// an unavailable LLM cannot prevent the daily refresh.
export async function runPriceSlot(slot: string) {
  const runId = await JobRun.claim({
    jobId: priceSchedule.id, slot, trigger: 'schedule', tasks: ['componentPrices'], userId: null,
  });
  if (!runId) return;
  const result = await recordPriceRefresh(runId);
  await JobRun.finish(runId, result);
}

export async function recordPriceRefresh(runId: number) {
  let report = '', error: string | null = null;
  try {
    const result = await refreshComponentPrices();
    report = result.saved.join(', ') + (result.productionVerified ? '. Production verified.' : '');
    error = result.errors.join('; ') || null;
  } catch (e) {
    error = (e as Error).message;
  }
  if (error) log.warn('Component price refresh incomplete', error);
  await JobRun.addAction(runId, {
    at: new Date().toISOString(), tool: 'refresh_component_prices', detail: [report, error].filter(Boolean).join(' '),
  });
  return { status: error ? 'failed' as const : 'ok' as const, report, error };
}
