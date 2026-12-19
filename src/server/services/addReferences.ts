import { emitPinEvent } from '@/server/events';
import Notification from '@/server/model/notification';
import Pin from '@/server/model/pin';
import PinReference from '@/server/model/pinReference';
import { invalidatePin } from '@/server/services/cache';
import { recordPinUpdate, trackable } from '@/server/services/pinUpdates';
import { referencesToAdd } from '@/lib/duplicateDraft';
import { formDates, pinToForm } from '@/lib/pinForm';
import type { PinJson, PinReferenceJson } from '@/lib/types';

// Adds references to a pin on someone's behalf, and only adds: links the pin
// already has are skipped, nothing is edited or removed, and the pin's author
// is notified. For someone who brings their link to a pin instead of a
// duplicate (POST /api/pins/:id/references), and for a suggestion whose AI
// review found pages backing it (src/server/services/suggestions.ts).
//
// Undefined when the pin is gone; otherwise what was added, which may be
// nothing, and the pin as it now stands. What they moved goes in the pin's
// Updates pane; relatedPinId names the newer pin of the same event they came
// from (services/duplicateFeed.ts).
export async function addReferences(
  pinId: number,
  candidates: Partial<PinReferenceJson>[],
  userId: number,
  { relatedPinId, trusted = true }: { relatedPinId?: number; trusted?: boolean } = {},
) {
  // The whole pin: update() rewrites every column.
  const { pin } = await Pin.queryById(pinId);
  if (!pin) {
    return undefined;
  }
  const isOwnerOrTrusted = trusted || Number(pin.userId) === Number(userId);
  const before = trackable(pin);
  const fresh = referencesToAdd({ sourceUrl: pin.sourceUrl, references: pin.references.map((r) => ({ url: r.url })) }, candidates as { url: string }[]);
  if (!fresh.length) {
    return { added: [] as typeof fresh, pin };
  }
  // Credited to whoever brought them, unless that is the pin's own author.
  const addedByUserId = Number(pin.userId) === Number(userId) ? null : userId;
  fresh.forEach((r) =>
    pin.addReference(
      new PinReference({
        ...r,
        // Untrusted third-party contributions cannot claim higher confidence
        // or override dates without the author's or an admin's edit.
        ...(isOwnerOrTrusted
          ? {}
          : {
              startDate: undefined,
              endDate: undefined,
              confidence: Math.min(Number((r as Partial<PinReferenceJson>).confidence ?? 50), 50),
            }),
        addedByUserId,
      }),
    ),
  );

  // A more confident reference moves the pin's dates, as saving the form
  // would. Only for all-day pins, and only when the edit comes from the
  // author, an admin, or an approved suggestion/duplicate merge.
  if (pin.allDay && isOwnerOrTrusted) {
    const { dates, overridden } = formDates(pinToForm(pin.toJSON() as PinJson));
    if (overridden || pin.sourceStartDateTime) {
      Object.assign(pin, dates);
    }
  }

  const { pin: updated } = await pin.update();
  await recordPinUpdate({
    pinId,
    kind: relatedPinId ? 'duplicate' : 'reference',
    userId,
    relatedPinId,
    before,
    after: updated,
    references: fresh as PinReferenceJson[],
    postedAt: updated.utcCreatedDateTime,
  });
  if (updated.userId != null && Number(updated.userId) !== Number(userId)) {
    await Notification.create({ userId: Number(updated.userId), actorId: userId, type: Notification.types.reference, pinId });
  }
  // Do not let an untrusted third-party link rewrite another author's pin
  // title/description/longFormSummary or spend LLM background refreshes.
  emitPinEvent('update', updated, { userId, ...(!isOwnerOrTrusted ? { lightweight: true } : {}) });
  try {
    invalidatePin(pinId);
  } catch {
    // Outside a Next.js server (suggestions:review), there is no page cache to expire.
  }
  return { added: fresh, pin: updated };
}
