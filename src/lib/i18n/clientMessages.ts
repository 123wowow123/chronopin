// Trims the serialized RSC i18n payload sent by RootLayout to the namespaces
// global chrome and shared cards/pins actually read on the client, while
// letting route layouts/pages add route-specific namespaces via <I18nScope>.

import type { Messages } from './translate';

export type MessageNamespace = keyof Messages;

// Pure server-only namespaces (0 'use client' consumers) plus route-scoped
// heavy namespaces supplied by <I18nScope> on their respective routes.
const EXCLUDED_FROM_ROOT = new Set<string>([
  'predictions',
  'about',
  'legal',
  'meta',
  'alerts',
  'unconfirmed',
  'form',
  'heavy',
  'election',
]);

export function rootClientMessages(messages: Messages): Partial<Messages> {
  const trimmed: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(messages as Record<string, unknown>)) {
    if (EXCLUDED_FROM_ROOT.has(key)) continue;
    if (key === 'person') {
      // SearchBox only needs octagon axis names globally; full person copy
      // (~18-35 KB) is scoped to /people, /person/[slug], /companies, /search.
      const p = value as Record<string, unknown>;
      trimmed.person = { octagon: p.octagon };
      continue;
    }
    if (key === 'guides') {
      // GlobalMusicPlayerBar and pin tracklists only read guides.music; other
      // guide dictionaries (~13-25 KB) are scoped to /travel, /activities,
      // /products, /cars, and /construction.
      const g = value as Record<string, unknown>;
      trimmed.guides = { music: g.music };
      continue;
    }
    if (key === 'profile') {
      // Shared map/menu/listing controls only read these 5 keys; full profile
      // copy (~6-12 KB) is scoped to /profile/* and /people.
      const pr = value as Record<string, unknown>;
      trimmed.profile = {
        blocked: pr.blocked,
        unblockFailed: pr.unblockFailed,
        locationUseDevice: pr.locationUseDevice,
        locationUnavailable: pr.locationUnavailable,
        locationDenied: pr.locationDenied,
      };
      continue;
    }
    trimmed[key] = value;
  }
  return trimmed as Partial<Messages>;
}

export function pickClientMessages(
  messages: Messages,
  namespaces: readonly MessageNamespace[],
): Partial<Messages> {
  const picked: Partial<Record<MessageNamespace, unknown>> = {};
  for (const ns of namespaces) {
    picked[ns] = messages[ns];
  }
  return picked as Partial<Messages>;
}
