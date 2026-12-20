import profiles from '@/server/data/restaurantMenus.json';
import {
  restaurantMenuState,
  restaurantSourceKey,
  type RestaurantMenuProfile,
} from './restaurantMenuHelpers';

export * from './restaurantMenuHelpers';

// Match the original opening source, rather than database IDs that differ
// between installations. Never borrow another branch's menu or promotions.
export function restaurantMenuFor(sourceUrl: string | null | undefined): RestaurantMenuProfile | undefined {
  if (!sourceUrl) return undefined;
  return (profiles as RestaurantMenuProfile[]).find(
    (profile) => restaurantSourceKey(profile.pinSourceUrl) === restaurantSourceKey(sourceUrl),
  );
}

export function restaurantMenuRescrapeCandidates(today: string): RestaurantMenuProfile[] {
  return (profiles as RestaurantMenuProfile[]).filter((profile) => restaurantMenuState(profile, today).rescrapeCandidate);
}
