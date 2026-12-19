import * as db from '@/server/db';
import { after } from 'next/server';
import { emitPinEvent } from '@/server/events';
import { refreshGameInfo } from './gameInfo';
import { HttpError } from '@/server/http';
import CompanyFollow from '@/server/model/companyFollow';
import Follow from '@/server/model/follow';
import Pin from '@/server/model/pin';
import PinRating from '@/server/model/pinRating';
import PinReference from '@/server/model/pinReference';
import { delayProblem } from '@/lib/delay';
import { attributeReferences } from '@/lib/referenceAttribution';
import { parseScrapedStocks } from '@/lib/stocks';
import { parseScrapedCompetitors } from '@/lib/competitors';
import { saveCompetitors } from '../model/pinCompetitor';
import { bodyCategories } from '@/lib/categories';
import { parseTags } from '@/lib/tags';
import PinTag from '@/server/model/pinTag';
import { rejectDuplicateSourceUrl } from '@/server/services/duplicatePin';
import { invalidatePin } from '@/server/services/cache';
import { welcomeToThread } from '@/server/services/watchAlerts';
import { reslotSeries, seriesPinFor } from '@/server/scrape/modelSeries';
import { tagIfFrontier } from './frontierTag';
import { prequelPinFor, reslotSequels } from '@/server/scrape/prequel';
import { applyPrebuiltWikis, type PrebuiltResult, type PrebuiltWiki } from '@/server/services/prebuiltWikis';
import { flightPathProblem, saveFlightPath } from '@/server/services/pinFlightPath';
import { saveTitlePower } from '@/server/model/pinPower';
import { addPinStocksQuietly } from '@/server/services/pinStocks';
import log from '@/server/util/log';
import { citePostedSummary } from '@/server/extract/references';
import { authoredScore } from '@/server/extract/pinSentiment';
import PinSentiment from '@/server/model/pinSentiment';
import type User from '@/server/model/user';

// Creates a pin authored by user (POST /api/pins: the signed-in user; POST
// /api/admin/pins: a user the admin posts for). Besides the pin's own fields
// the body may carry stocks: [{ symbol, name?, relation: company|related|
// supplier, note? }] (a scrape's, see GET /api/scrape), which are checked on
// Nasdaq and added once the pin is saved, and tags: ["Artemis", ...] (or one
// comma-separated string), the pin's own tags (src/lib/tags.ts), and
// categories: ["Anime", ...] (or the old category: "Anime"), its category
// tags from src/lib/categories.ts - a category among its tags is one. A body with
// no parentId at all is threaded like a scrape: a later anime season responds
// to its earlier season's pin (server/scrape/prequel.ts), and an AI model's
// release or update to its line's previous one (server/scrape/modelSeries.ts);
// parentId: null posts it on its own. A flightPath: { points: [[lat, lng], ...],
// label?, sourceUrl?, estimated? } is drawn from the pin's place on its page
// (src/server/services/pinFlightPath.ts). Either way, later seasons or versions
// that answered an earlier one move under this one when it now comes between.
// A company pin's sentiment (-1..1) and productLine, when sent, are its score for
// the company graph (authoredScore), so the save makes no scoring call.
//
// prebuilt is for an admin's post (services/adminPins.ts) of a pin whose link
// wikis were written elsewhere: each is saved on its link before the save's
// listeners run, which then skip the wiki pipeline (no page fetch, no API
// call). Links it leaves out stay pending. The caller has already checked their
// shape (parsePrebuiltWikis), so a malformed one fails the post with nothing
// created; a wiki that fails to save afterwards is reported in report.wikis
// and does not fail the pin.
export type CreatePinOptions = { noBrowser?: boolean; prebuilt?: PrebuiltWiki[]; report?: { wikis?: PrebuiltResult[] } };

export function validatePinLinks(pin: Pin): string | undefined {
  if (pin.sourceUrl != null && String(pin.sourceUrl).trim() !== '') {
    if (typeof pin.sourceUrl !== 'string' || !/^https?:\/\//i.test(pin.sourceUrl.trim())) {
      return 'sourceUrl must be an http(s) link';
    }
  }
  for (const merchant of pin.merchants ?? []) {
    if (merchant?.url != null && String(merchant.url).trim() !== '') {
      if (typeof merchant.url !== 'string' || !/^https?:\/\//i.test(merchant.url.trim())) {
        return 'Merchant URL must be an http(s) link';
      }
    }
  }
  return undefined;
}

export async function createPin(body: Record<string, any>, user: User, { noBrowser = false, prebuilt, report }: CreatePinOptions = {}) {
  const pin = new Pin(body);
  // API callers cannot supply identity ids or audit timestamps (prevents
  // Pin_id_seq exhaustion via advanceIdSequence and timestamp forgery).
  (pin as { id?: number }).id = undefined;
  pin.utcCreatedDateTime = undefined;
  pin.utcUpdatedDateTime = undefined;
  pin.utcDeletedDateTime = undefined;
  const stocks = parseScrapedStocks(body.stocks);
  const competitors = parseScrapedCompetitors(body.competitors);
  const tags = parseTags(body.tags);
  const score = authoredScore(body);
  pin.categories = bodyCategories(body, tags);
  // Citations written [S] and [n] become links to the source and references.
  pin.longFormSummary = citePostedSummary(pin.longFormSummary, pin.sourceUrl, pin.references) ?? pin.longFormSummary;
  pin.setUser(user);
  const problem =
    validatePinLinks(pin) ??
    (typeof score === 'string' ? score : undefined) ??
    PinReference.problem(pin.references) ??
    PinRating.problem(pin.ratings) ??
    delayProblem(pin) ??
    (body.flightPath ? flightPathProblem(body.flightPath) : undefined);
  if (problem) {
    throw new HttpError(400, problem);
  }
  await rejectDuplicateSourceUrl(pin);
  if (body.parentId === undefined) pin.parentId = ((await prequelPinFor(pin)) ?? (await seriesPinFor(pin)))?.id;
  // A new pin's references are all its author's.
  attributeReferences(pin.references, { existing: [], editorId: user.id, authorId: user.id });

  const { pin: saved } = await pin.save();
  // A reply the author marked a subthread (Pin.subthread, 0239); only a reply can be one.
  if (body.subthread === true && saved.parentId) await db.query(`UPDATE "Pin" SET "subthread" = true WHERE "id" = $1`, [saved.id]);
  if (tags?.length) await PinTag.setUserTags(saved.id, tags);
  if (body.flightPath) await saveFlightPath(saved.id, body.flightPath);
  if (score && typeof score !== 'string') await PinSentiment.setAuthored(saved.id, score);
  if (prebuilt?.length) {
    const wikis = await applyPrebuiltWikis(prebuilt, { pinId: saved.id }).catch((err): PrebuiltResult[] => {
      log.warn(`prebuilt wikis for pin ${saved.id} failed:`, (err as Error).message);
      return prebuilt.map((w) => ({ url: w.url, status: 'error', message: (err as Error).message || 'Failed' }));
    });
    if (report) report.wikis = wikis;
  }
  emitPinEvent('save', saved, { userId: user.id, noBrowser, prebuiltWikis: !!prebuilt?.length });
  // Everyone following the pin's company hears about it, and so does everyone
  // following its author. Told after the response, like the stock lookup below.
  after(() =>
    CompanyFollow.notifyNewPin({ pinId: saved.id, companyId: saved.companyId, authorId: user.id }).catch((err) =>
      log.warn('telling company followers failed:', (err as Error).message),
    ),
  );
  after(() =>
    Follow.notifyNewPin({ pinId: saved.id, authorId: user.id }).catch((err) =>
      log.warn('telling followers failed:', (err as Error).message),
    ),
  );
  invalidatePin(saved.id);
  // A response joins its parent's thread, and whoever watches that thread.
  if (saved.parentId) {
    invalidatePin(saved.parentId);
    after(() => welcomeToThread(saved.id, user.id));
  }
  await Promise.all([
    reslotSequels({ id: saved.id, sourceUrl: pin.sourceUrl, categories: pin.categories, ratings: pin.ratings }),
    reslotSeries({ id: saved.id, title: pin.title, company: pin.company }),
  ])
    .then((results) => results.flat())
    .then((moved) => {
      moved.flatMap((m) => [m.id, m.from, m.to]).forEach((id) => id && invalidatePin(id));
      // Later seasons moved under a pin with no parent of its own: it now heads
      // their thread, so that thread's watchers hear about it too.
      if (moved.length && !saved.parentId) after(() => welcomeToThread(saved.id, user.id));
    })
    .catch((err) => log.warn('re-slotting later seasons failed:', (err as Error).message));
  // A model pin that led its year's cost/quality frontier is tagged so, once.
  after(() =>
    tagIfFrontier(saved.id)
      .then((added) => added && invalidatePin(saved.id))
      .catch((err) => log.warn('frontier tag failed:', (err as Error).message)),
  );
  if (stocks.length) after(() => addPinStocksQuietly(saved.id, stocks));
  // The rivals the scrape named; the productCompetitors task links and sources them.
  if (competitors.length) await saveCompetitors(saved.id, competitors.map((c, i) => ({ rank: i + 1, name: c.name, maker: c.maker, competitorPinId: null, summary: c.summary, sourceUrl: null }))).catch((err) => log.warn('saving competitors failed:', (err as Error).message));
  await saveTitlePower(saved.id, saved.title, saved.sourceUrl ?? null).catch((err) => log.warn('reading the title\'s power failed:', (err as Error).message));
  // A game's maturity rating, platforms and scores, from its Steam page.
  after(() => refreshGameInfo(saved.id).catch((err) => log.warn('game info lookup failed:', (err as Error).message)));

  // Answered from the database, so the response is exactly what a reload shows.
  const { pin: stored } = await Pin.queryById(saved.id, user.id);
  return stored ?? saved;
}
