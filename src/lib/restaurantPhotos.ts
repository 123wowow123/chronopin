import { blobUrl } from './appConfig';
import { restaurantDishImages, type RestaurantMenuProfile, type RestaurantPhoto } from './restaurantMenuHelpers';

export type RestaurantCardPhoto = Pick<RestaurantPhoto, 'src' | 'alt' | 'credit'> & { sourceUrl?: string; originalUrl?: string; caption?: string };

export function restaurantCardPhotos(photos: (RestaurantCardPhoto | undefined)[]): RestaurantCardPhoto[] {
  const seen = new Set<string>();
  const out: RestaurantCardPhoto[] = [];
  for (const photo of photos) {
    if (!photo?.src) continue;
    const src = blobUrl(photo.src) ?? photo.src;
    if (seen.has(src) || (photo.originalUrl && seen.has(photo.originalUrl))) continue;
    seen.add(src);
    if (photo.originalUrl) seen.add(photo.originalUrl);
    out.push(src === photo.src ? photo : { ...photo, src });
    if (out.length >= 10) break;
  }
  return out;
}

export function restaurantProfilePhotos(profile?: RestaurantMenuProfile): RestaurantCardPhoto[] {
  return restaurantCardPhotos([
    profile?.photo, ...profile?.photos ?? [],
    ...profile?.menus.flatMap((menu) => menu.items.flatMap((item) => restaurantDishImages(item).map((image) => ({ ...image, alt: image.caption, caption: image.caption })))) ?? [],
  ]);
}
