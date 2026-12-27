import '../env';
import { getPool } from '@/server/db';
import { refreshComponentPrices } from '@/server/jobs/componentPrices';

refreshComponentPrices().then(report => {
  console.log(JSON.stringify(report, null, 2));
  if (report.errors.length) process.exitCode = 1;
}).catch(e => {
  console.error(e.message);
  process.exitCode = 1;
}).finally(() => getPool().end());
