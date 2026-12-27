import sharp from 'sharp';
import { revalidateTag } from 'next/cache';
import * as db from '@/server/db';
import { TAGS, invalidatePin } from './cache';
import { HttpError } from '@/server/util/httpError';
import type { RestaurantContentProfile } from '@/server/restaurantContentValidation';
import { contentForSource } from '@/server/model/restaurantContent';
import { specialVenueForSource } from '@/server/model/restaurantSpecialVenue';
import { blobUrl } from '@/lib/appConfig';
import { restaurantSourceKey, type RestaurantMenuProfile } from '@/lib/restaurantMenus';
import { attachInferredMenuRatings } from '@/lib/restaurantReviewRatings';
import type { RestaurantDetails } from '@/lib/restaurantDetails';

export type RestaurantPinData = {
  menuProfile?: RestaurantMenuProfile;
  details?: RestaurantDetails;
  priceRange?: string;
};

export async function verifyRestaurantTilePhoto(profile: RestaurantContentProfile) {
  if (!profile.tile?.image) return;
  const fetchUrl = blobUrl(profile.tile.image) ?? profile.tile.image;
  try {
    const response = await fetch(fetchUrl, { signal: AbortSignal.timeout(15000), redirect: 'error' });
    if (!response.ok) throw new Error('Not public');
    const { width, height } = await sharp(Buffer.from(await response.arrayBuffer())).metadata();
    if (!width || !height) throw new Error('Not an image');
  } catch { throw new HttpError(400, 'Tile photo must be a publicly accessible, decodable image'); }
}
export async function invalidateRestaurantContent(sourceUrl: string) {
  const host = new URL(sourceUrl).hostname.replace(/^www\./, '');
  const pins = await db.query<{ id: number; sourceUrl: string }>('SELECT "id", "sourceUrl" FROM "Pin" WHERE "sourceUrl" ILIKE $1 AND "utcDeletedDateTime" IS NULL', [`%${host}%`]);
  for (const pin of pins) if (restaurantSourceKey(pin.sourceUrl) === restaurantSourceKey(sourceUrl)) invalidatePin(pin.id);
  revalidateTag(TAGS.restaurantContent, { expire: 0 });
}

function combineMenuProfile(
  content: Awaited<ReturnType<typeof contentForSource>>,
  special: Awaited<ReturnType<typeof specialVenueForSource>>,
): RestaurantMenuProfile | undefined {
  const ordinary = content?.profile.menu;
  if (!special) {
    return ordinary ? { ...ordinary, menus: attachInferredMenuRatings(ordinary.menus), specials: [] } : undefined;
  }
  if (!ordinary) {
    return { ...special.profile, menus: attachInferredMenuRatings(special.profile.menus) };
  }
  const menus = new Map(ordinary.menus.map((menu) => [menu.label, menu]));
  for (const menu of special.profile.menus) menus.set(menu.label, menu);
  return { ...ordinary, ...special.profile, menus: attachInferredMenuRatings([...menus.values()]) };
}

export async function restaurantPinDataFor(sourceUrl: string | null | undefined): Promise<RestaurantPinData> {
  if (!sourceUrl?.trim()) return {};
  const normalized = sourceUrl.trim();
  const [content, special] = await Promise.all([
    contentForSource(normalized),
    specialVenueForSource(normalized),
  ]);
  const menuProfile = combineMenuProfile(content, special);
  const details: RestaurantDetails | undefined =
    content?.profile.details ??
    (special
      ? {
          pinSourceUrl: special.profile.pinSourceUrl,
          name: special.profile.name,
          websiteUrl: special.profile.websiteUrl ?? null,
          phone: null,
          checkedAt: special.profile.checkedAt,
          openingHours: [],
        }
      : undefined);
  return {
    menuProfile,
    details,
    priceRange: content?.profile.tile?.priceRange ?? undefined,
  };
}

// Ordinary menus and offer menus have separate management APIs. Combine them
// on pin pages; offer menus win when both records share a label.
export async function restaurantMenuProfileFor(sourceUrl: string | null | undefined) {
  if (!sourceUrl?.trim()) return undefined;
  return (await restaurantPinDataFor(sourceUrl)).menuProfile;
}
