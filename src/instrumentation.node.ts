// Loading the config at startup makes a misconfigured production server (e.g.
// no SESSION_SECRET) exit at once; Next.js would otherwise stay up and answer
// every request with a 500.
export async function checkConfig() {
  try {
    await import('@/server/config');
  } catch (err) {
    console.error(err instanceof Error ? err.message : err);
    process.exit(1);
  }
}

// Timed jobs that live in the server process. Each checks its own admin
// setting, so one that is off costs a query now and then.
export function startSchedules() {
  void import('@/server/services/dailyJobSchedule').then(({ startDailyJobSchedule }) => startDailyJobSchedule());
  void import('@/server/services/watchAlerts').then(({ startWatchAlerts }) => startWatchAlerts());
  void import('@/server/services/moveAlerts').then(({ startMoveAlerts }) => startMoveAlerts());
  void import('@/server/services/weeklyDigest').then(({ startWeeklyDigest }) => startWeeklyDigest());
  void import('@/server/services/searchAlerts').then(({ startSearchAlerts }) => startSearchAlerts());
  void import('@/server/services/prepaidPlans').then(({ startPrepaidReminders }) => startPrepaidReminders());
  void import('@/server/services/sponsoredReview').then(({ startSponsoredReview }) => startSponsoredReview());
  void import('@/server/services/siteCard').then(({ warmSiteCard }) => warmSiteCard()).catch((err: Error) => console.warn(`share collage: ${err.message}`));
  void import('@/server/services/predictionRecords').then(({ startPredictionRecords }) => startPredictionRecords());
  void import('@/server/services/listingPrices').then(({ startListingPriceRefresh }) => startListingPriceRefresh());
  void import('@/server/services/steamPlayerSampling').then(({ startSteamPlayerSampling }) => startSteamPlayerSampling());
}
