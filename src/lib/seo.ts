// URLs, metadata and structured data (JSON-LD) for public pages.

import type { Metadata } from 'next';
import { blobUrl, siteDescription, siteName, siteUrl } from './appConfig';
import { slugify } from './categories';
import { pinDelay } from './delay';
import type { PinEventInfoJson } from './eventInfo';
import { plainText } from './format';
import { DEFAULT_LOCALE, languageAlternates, languageTag, localizePath, type Locale } from './i18n/config';
import { isRestaurantPin } from './restaurantTimeline';
import type { PinReview } from './pinReviews';
import type { PinJson } from './types';

export function absoluteUrl(path: string): string {
  return `${siteUrl}${path.startsWith('/') ? path : `/${path}`}`;
}

// The canonical path of a pin page: its id, then its title as a slug for
// readable, keyword-bearing URLs. The id alone is enough to find the pin, so
// a renamed pin's old links still resolve (and redirect to the new slug).
// A translated pin keeps its own title's slug: one slug in every language.
export function pinPath(pin: Pick<PinJson, 'id' | 'title'> & { originalTitle?: string }): string {
  const slug = slugify(pin.originalTitle || pin.title || '').slice(0, 80).replace(/-+$/, '');
  return slug ? `/pin/${pin.id}/${slug}` : `/pin/${pin.id}`;
}

// The first image a pin can show: its thumb, or the original when there is none.
export function pinImage(pin: PinJson): { url: string; width?: number; height?: number } | null {
  const image = pin.media?.find((m) => String(m.type) === '1');
  if (!image) {
    return null;
  }
  if (image.thumbName) {
    return { url: blobUrl(image.thumbName)!, width: image.thumbWidth, height: image.thumbHeight };
  }
  return image.originalUrl ? { url: image.originalUrl, width: image.originalWidth, height: image.originalHeight } : null;
}

// Metadata fields for parameterized, filtered, or search pages: follow links to
// pins, do not index, and clear any parent canonical/hreflang inherited from
// [lang]/layout.tsx so Google never receives a conflicting canonical on noindex.
export const NOINDEX_FOLLOW: Pick<Metadata, 'robots' | 'alternates'> = {
  robots: { index: false, follow: true },
  alternates: {},
};

// Whether any of `keys` (or any query parameter at all if omitted) has a
// non-empty value in Next.js `searchParams`.
export function hasQueryParam(params: Record<string, string | string[] | undefined>, keys?: readonly string[]): boolean {
  const check = keys ?? Object.keys(params);
  return check.some((key) => {
    const value = params[key];
    return Array.isArray(value) ? value.some(Boolean) : Boolean(value);
  });
}

// Shared metadata builder for /tag and /company landing pages so thin or
// English-only topics emit consistent robots and OpenGraph fields.
export function topicMetadata({
  title,
  description,
  locale,
  links,
  images,
  indexable,
  translationsIndexable,
}: {
  title: string;
  description: string;
  locale: Locale;
  links: { canonical: string; languages?: Record<string, string> };
  images: { url: string; width?: number; height?: number; alt?: string }[];
  indexable: boolean;
  translationsIndexable: boolean;
}): Metadata {
  const index = indexable && (locale === DEFAULT_LOCALE || translationsIndexable);
  return {
    title,
    description,
    alternates: links,
    ...(index ? {} : { robots: { index: false, follow: true } }),
    openGraph: { type: 'website', siteName, url: links.canonical, title: `${title} · ${siteName}`, description, images },
    twitter: { card: 'summary_large_image', title: `${title} · ${siteName}`, description, images: images.map((i) => i.url) },
  };
}

export function pinDescription(pin: PinJson): string {
  return plainText(pin.description || pin.longFormSummary || `${pin.title} on ${siteName}`, 160);
}

export function pinMetadata(pin: PinJson, locale: Locale = DEFAULT_LOCALE, offered?: readonly Locale[]): Metadata {
  const links = languageAlternates(pinPath(pin), locale, offered);
  const path = links.canonical;
  const description = pinDescription(pin);
  // Every pin's generated share card: its pictures, countdown and map.
  const images = [{ url: `/og/pin/${pin.id}`, width: 1200, height: 630, alt: pin.title }];

  return {
    title: pin.title,
    description,
    alternates: links,
    openGraph: {
      type: 'article',
      url: path,
      locale: languageTag(locale).replace('-', '_'),
      title: pin.title,
      description,
      siteName,
      publishedTime: pin.utcCreatedDateTime,
      modifiedTime: pin.utcUpdatedDateTime || pin.utcCreatedDateTime,
      section: pin.categories?.[0],
      images,
    },
    twitter: {
      card: 'summary_large_image',
      title: pin.title,
      description,
      images: images.map((i) => i.url),
    },
  };
}

// Categories that are a gathering people go to: a conference or a festival
// always is. A match or a show is too, unless the pin is really about a deal,
// a product or a release that merely involves a sport or a musician. A show
// has a doors time, which a music product or album release (all day) lacks.
const EVENT_CATEGORIES = ['Conference', 'Festival'];
const PRIVATE_EVENT_TAGS = ['Wedding', 'Engagement'];
const NOT_EVENT_CATEGORIES = [
  'Business', 'Finance', 'Economy', 'Law', 'Justice', 'Labour', 'Policy', 'Architecture', 'Property', 'Retail', 'Fashion',
  'Electronics', 'Audio', 'Movie', 'TV', 'Anime', 'Gaming',
];

// Whether a pin is an event Google would list: a place people can go to, for
// a gathering open to the public. Most pins with a place are not - an anime
// placed at its studio, an earnings call at the head office, a law where it
// was passed - and Google's guidelines rule out marking those as events.
export function isAttendableEvent(pin: PinJson): boolean {
  const hasPlace = !!pin.address || (pin.latitude != null && pin.longitude != null);
  if (!hasPlace) {
    return false;
  }
  // A private ceremony is not open to the public, whatever its category.
  if (pin.tags?.some((t) => PRIVATE_EVENT_TAGS.includes(t.name))) {
    return false;
  }
  const categories = pin.categories ?? [];
  if (categories.some((c) => EVENT_CATEGORIES.includes(c))) {
    return true;
  }
  if (categories.some((c) => NOT_EVENT_CATEGORIES.includes(c))) {
    return false;
  }
  return categories.includes('Sports') || (categories.includes('Music') && !pin.allDay);
}

// Tags that make a pin a place people pay to enter (a museum, a theme park):
// it has no Event markup of its own, but its admission price and ticket link
// are shown, and stay shown after it opens - admission is ongoing.
export const VENUE_TAGS = [
  'museum', 'art museum', 'science museum', 'history museum', 'gallery', 'art gallery', 'exhibition', 'planetarium', 'observatory',
  'theme park', 'amusement park', 'water park', 'zoo', 'aquarium', 'garden', 'botanical garden', 'attraction', 'tourist attraction',
  'stadium', 'arena', 'amphitheater', 'amphitheatre', 'theater', 'theatre', 'concert hall', 'opera house', 'music venue',
  'concert venue', 'venue', 'cinema', 'movie theater', 'racetrack', 'speedway', 'observation deck',
];

export function isTicketedVenue(pin: PinJson): boolean {
  const hasPlace = !!pin.address || (pin.latitude != null && pin.longitude != null);
  return hasPlace && !!pin.tags?.some((tag) => typeof tag?.name === 'string' && VENUE_TAGS.includes(tag.name.trim().toLowerCase()));
}

// The Event's offers: the ticket price, sale state and link read off the
// event's pages (PinEventInfo), else the pin's own price. A price without a
// currency is left out rather than assumed to be dollars.
export function eventOffers(pin: PinJson, eventInfo: PinEventInfoJson | null | undefined, pageUrl: string) {
  const low = eventInfo?.lowPrice ?? pin.priceLowerBound ?? pin.price;
  const high = eventInfo?.lowPrice != null ? eventInfo.highPrice : (pin.priceUpperBound ?? pin.price);
  const currency = (eventInfo?.lowPrice != null ? eventInfo.priceCurrency : null) || pin.priceCurrency;
  const priced = low != null && !!currency;
  const availability = eventInfo?.availability;
  if (!priced && !availability && !eventInfo?.ticketUrl) {
    return undefined;
  }
  const range = priced && low != null && high != null && high > low;
  return {
    '@type': range ? 'AggregateOffer' : 'Offer',
    url: eventInfo?.ticketUrl || pin.sourceUrl || pageUrl,
    ...(priced ? (range ? { lowPrice: low, highPrice: high } : { price: low }) : {}),
    ...(priced ? { priceCurrency: currency } : {}),
    ...(availability ? { availability: `https://schema.org/${availability}` } : {}),
    ...(availability === 'PreOrder' && eventInfo?.onSaleDate ? { validFrom: eventInfo.onSaleDate } : {}),
  };
}

// JSON-LD for a pin page: the page is an Article about the pin, and when the
// pin is an event people can attend (isAttendableEvent) it is also about that
// Event. organizerUrl: the website of the pin's company, which hosts it.
// eventInfo: its performers and tickets, as read off its pages.
//
// Critic scores (IMDb, Rotten Tomatoes, MyAnimeList, ...) are shown on the
// page but not marked up: Google's review snippet guidelines forbid ratings
// gathered from other websites. Sourced written reviews of a product or a
// restaurant are marked up apart, by entityJsonLd.
export function pinJsonLd(
  pin: PinJson,
  locale: Locale = DEFAULT_LOCALE,
  { organizerUrl, eventInfo }: { organizerUrl?: string | null; eventInfo?: PinEventInfoJson | null } = {},
) {
  const url = absoluteUrl(localizePath(pinPath(pin), locale));
  const offers = eventOffers(pin, eventInfo, url);
  // The pin's own image, or its generated share card: Google wants an image
  // on every Event and Article.
  const imageUrl = pinImage(pin)?.url ?? absoluteUrl(`/og/pin/${pin.id}`);
  const description = pinDescription(pin);
  const organizer = pin.company
    ? {
        '@type': 'Organization',
        name: pin.company,
        ...(organizerUrl ? { url: organizerUrl } : {}),
        ...(pin.companyWikiUrl ? { sameAs: pin.companyWikiUrl } : {}),
      }
    : undefined;

  // An all-day pin with no end is that one day, so it ends on the day it
  // starts. A timed pin with no end has no end we know.
  const endDate = pin.utcEndDateTime
    ? eventDate(pin.utcEndDateTime, pin.allDay, true)
    : pin.allDay
      ? eventDate(pin.utcStartDateTime, true)
      : undefined;
  // A rescheduled event must say when it was first due (previousStartDate);
  // a delay with no known original date is simply scheduled for its new one.
  const delay = pinDelay(pin);
  const event = isAttendableEvent(pin)
    ? {
        '@type': 'Event',
        name: pin.title,
        description,
        url,
        startDate: eventDate(pin.utcStartDateTime, pin.allDay),
        ...(endDate ? { endDate } : {}),
        ...(pin.dateConfidence === 'cancelled'
          ? { eventStatus: 'https://schema.org/EventCancelled' }
          : delay
          ? { eventStatus: 'https://schema.org/EventRescheduled', previousStartDate: delay.from }
          : { eventStatus: 'https://schema.org/EventScheduled' }),
        eventAttendanceMode: 'https://schema.org/OfflineEventAttendanceMode',
        location: {
          '@type': 'Place',
          name: pin.address || pin.title,
          ...(pin.address ? { address: pin.address } : {}),
          ...(pin.latitude != null && pin.longitude != null
            ? { geo: { '@type': 'GeoCoordinates', latitude: pin.latitude, longitude: pin.longitude } }
            : {}),
        },
        image: [imageUrl],
        ...(organizer ? { organizer } : {}),
        ...(eventInfo?.performers.length
          ? {
              performer: eventInfo.performers.map((p) => ({ '@type': p.type, name: p.name, ...(p.url ? { sameAs: p.url } : {}) })),
            }
          : {}),
        ...(offers ? { offers } : {}),
      }
    : undefined;

  const article = {
    '@context': 'https://schema.org',
    '@type': 'Article',
    '@id': `${url}#article`,
    mainEntityOfPage: url,
    inLanguage: languageTag(locale),
    headline: pin.title.slice(0, 110),
    description,
    image: [imageUrl],
    datePublished: pin.utcCreatedDateTime,
    dateModified: pin.utcUpdatedDateTime || pin.utcCreatedDateTime,
    ...(pin.categories?.length ? { articleSection: pin.categories[0] } : {}),
    ...(pin.categories?.length || pin.tags?.length ? { keywords: [...(pin.categories ?? []), ...(pin.tags ?? []).map((t) => t.name)] } : {}),
    ...(pin.user?.userName ? { author: { '@type': 'Person', name: pin.user.userName } } : {}),
    // The dates the pin is about, so an answer engine reads "when" off the
    // markup for every pin, not only for one marked up as an Event.
    temporalCoverage: temporalCoverage(pin),
    publisher: publisherJsonLd(),
    ...(pin.sourceUrl ? { isBasedOn: pin.sourceUrl } : {}),
    ...(event ? { about: event } : {}),
    // A pin that is no Event is still about its company: named, and linked to
    // its Wikipedia page, so the entity is not left to guesswork.
    ...(!event && organizer ? { mentions: organizer } : {}),
  };

  const breadcrumbs = {
    '@context': 'https://schema.org',
    '@type': 'BreadcrumbList',
    itemListElement: [
      { '@type': 'ListItem', position: 1, name: siteName, item: siteUrl },
      { '@type': 'ListItem', position: 2, name: pin.title, item: url },
    ],
  };

  return [article, breadcrumbs];
}

// The outlet of a stored review, read off its url ("www.caranddriver.com"
// -> "caranddriver.com"): the reviews keep no author or outlet name.
function reviewOutlet(url: string): { name: string; url: string } | null {
  try {
    const u = new URL(url);
    return { name: u.hostname.replace(/^www\./, ''), url: u.origin };
  } catch {
    return null;
  }
}

// A Review node per stored independent review (a tasting, road test or
// critic's write-up), written by the outlet that published it. Only reviews
// with a quote are marked up, because the quote is what the page shows; the
// star count is left off: they carry no rating of their own.
export function reviewNodes(reviews: readonly PinReview[] | null | undefined, itemName: string) {
  return (reviews ?? []).flatMap((review) => {
    const outlet = reviewOutlet(review.url);
    const quote = review.quote?.trim();
    if (!outlet || !quote) {
      return [];
    }
    return [
      {
        '@type': 'Review',
        url: review.url,
        ...(review.title ? { name: review.title } : {}),
        reviewBody: quote,
        ...(review.publishedDate ? { datePublished: review.publishedDate } : {}),
        author: { '@type': 'Organization', ...outlet },
        publisher: { '@type': 'Organization', ...outlet },
        itemReviewed: { '@type': 'Thing', name: itemName },
      },
    ];
  });
}

// Product, Restaurant, Hotel or SoftwareApplication markup for a pin with
// sourced independent reviews: a product when a taste, car or aircraft rubric
// exists, a restaurant when it is on a restaurant guide and has a place, a
// hotel with a place, software for an AI or video model. Google bars aggregating ratings from
// other websites, so no AggregateRating is written; each review stands on
// its own with its outlet as the author. Returns undefined when the pin has
// neither. The Product's offer is the pin's own priced listing.
type Rubric = { reviews: PinReview[] } | null | undefined;
type Rubrics = { taste?: Rubric; carPerf?: Rubric; gasCarPerf?: Rubric; dining?: Rubric; hotel?: Rubric; aircraftPerf?: Rubric; llmPerf?: Rubric; videoPerf?: Rubric };

export function entityJsonLd(
  pin: PinJson,
  locale: Locale,
  { taste, carPerf, gasCarPerf, dining, hotel, aircraftPerf, llmPerf, videoPerf }: Rubrics,
) {
  const url = absoluteUrl(localizePath(pinPath(pin), locale));
  const image = pinImage(pin)?.url ?? absoluteUrl(`/og/pin/${pin.id}`);
  const base = { '@context': 'https://schema.org', '@id': `${url}#entity`, name: pin.title, description: pinDescription(pin), image: [image], url };

  if (dining && isRestaurantPin(pin) && pin.address) {
    const review = reviewNodes(dining.reviews, pin.title);
    return {
      ...base,
      '@type': 'Restaurant',
      address: pin.address,
      ...(pin.latitude != null && pin.longitude != null ? { geo: { '@type': 'GeoCoordinates', latitude: pin.latitude, longitude: pin.longitude } } : {}),
      ...(pin.sourceUrl ? { sameAs: pin.sourceUrl } : {}),
      ...(review.length ? { review } : {}),
    };
  }

  if (hotel && pin.address) {
    const review = reviewNodes(hotel.reviews, pin.title);
    return {
      ...base,
      '@type': 'Hotel',
      address: pin.address,
      ...(pin.latitude != null && pin.longitude != null ? { geo: { '@type': 'GeoCoordinates', latitude: pin.latitude, longitude: pin.longitude } } : {}),
      ...(pin.sourceUrl ? { sameAs: pin.sourceUrl } : {}),
      ...(review.length ? { review } : {}),
    };
  }

  // An AI model is software; a video model likewise. Their reviews are
  // written about the model, and they have no offer unless the pin is priced.
  const software = llmPerf ?? videoPerf;
  if (software) {
    const review = reviewNodes(software.reviews, pin.title);
    return {
      ...base,
      '@type': 'SoftwareApplication',
      applicationCategory: 'AI model',
      operatingSystem: 'Web',
      ...(pin.company ? { author: { '@type': 'Organization', name: pin.company } } : {}),
      ...(review.length ? { review } : {}),
    };
  }

  const rubric = taste ?? carPerf ?? gasCarPerf ?? aircraftPerf;
  if (!rubric) {
    return undefined;
  }
  const review = reviewNodes([taste, carPerf, gasCarPerf, aircraftPerf].flatMap((r) => r?.reviews ?? []), pin.title);
  const priced = pin.price != null && !!pin.priceCurrency;
  return {
    ...base,
    '@type': 'Product',
    ...(pin.company ? { brand: { '@type': 'Brand', name: pin.company } } : {}),
    ...(priced ? { offers: { '@type': 'Offer', url: pin.sourceUrl || url, price: pin.price, priceCurrency: pin.priceCurrency } } : {}),
    ...(review.length ? { review } : {}),
  };
}

// The pin's dates as an ISO 8601 interval: "2027-10-12" for one all-day
// pin, "2027-10-12/2027-10-14" for a run of days (its last day, not the
// stored exclusive end), and the instants for a timed one.
export function temporalCoverage(pin: Pick<PinJson, 'utcStartDateTime' | 'utcEndDateTime' | 'allDay'>): string {
  const start = eventDate(pin.utcStartDateTime, pin.allDay);
  if (!pin.utcEndDateTime) {
    return start;
  }
  const end = eventDate(pin.utcEndDateTime, pin.allDay, true);
  return end > start ? `${start}/${end}` : start;
}

// JSON-LD for a /tag or /company page: a CollectionPage about the subject
// (the company as an Organization, linked to its website and Wikipedia
// page), listing its upcoming pins in order, each with its dates.
export function topicJsonLd({
  name,
  path,
  description,
  locale = DEFAULT_LOCALE,
  hub,
  company,
  pins,
}: {
  name: string;
  path: string;
  description: string;
  locale?: Locale;
  // The listing it belongs to: all tags or all companies.
  hub: { name: string; path: string };
  company?: { logoUrl: string | null; wikiUrl: string | null; websiteUrl: string | null };
  pins: PinJson[];
}) {
  const url = absoluteUrl(localizePath(path, locale));
  const about = company
    ? {
        '@type': 'Organization',
        name,
        ...(company.websiteUrl ? { url: company.websiteUrl } : {}),
        ...(company.wikiUrl ? { sameAs: company.wikiUrl } : {}),
        ...(company.logoUrl ? { logo: company.logoUrl } : {}),
      }
    : { '@type': 'Thing', name };
  const page = {
    '@context': 'https://schema.org',
    '@type': 'CollectionPage',
    '@id': `${url}#page`,
    url,
    name,
    description,
    inLanguage: languageTag(locale),
    isPartOf: { '@id': `${siteUrl}/#website` },
    about,
    mainEntity: {
      '@type': 'ItemList',
      itemListOrder: 'https://schema.org/ItemListOrderAscending',
      numberOfItems: pins.length,
      itemListElement: pins.map((pin, index) => ({
        '@type': 'ListItem',
        position: index + 1,
        url: absoluteUrl(localizePath(pinPath(pin), locale)),
        name: pin.title,
        // Its dates first, so the list itself says when each one is.
        description: `${temporalCoverage(pin)}: ${pinDescription(pin)}`,
      })),
    },
  };
  const breadcrumbs = {
    '@context': 'https://schema.org',
    '@type': 'BreadcrumbList',
    itemListElement: [
      { '@type': 'ListItem', position: 1, name: siteName, item: absoluteUrl(localizePath('/', locale)) },
      { '@type': 'ListItem', position: 2, name: hub.name, item: absoluteUrl(localizePath(hub.path, locale)) },
      { '@type': 'ListItem', position: 3, name, item: url },
    ],
  };
  return [page, breadcrumbs];
}

// A person's page: a ProfilePage about a schema.org Person, with the
// facts the page states (birth, party, office, where it is known) and the
// sources it quotes, plus its breadcrumb.
export function personJsonLd({
  name,
  path,
  description,
  locale = DEFAULT_LOCALE,
  person,
}: {
  name: string;
  path: string;
  description: string;
  locale?: Locale;
  person: {
    jobTitle: string | null;
    party: string | null;
    birthDate: string | null;
    deathDate: string | null;
    image: string | null;
    sameAs: string[];
  };
}) {
  const url = absoluteUrl(localizePath(path, locale));
  const about = {
    '@type': 'Person',
    name,
    ...(person.jobTitle ? { jobTitle: person.jobTitle } : {}),
    ...(person.party ? { affiliation: { '@type': 'PoliticalParty', name: person.party } } : {}),
    ...(person.birthDate ? { birthDate: person.birthDate } : {}),
    ...(person.deathDate ? { deathDate: person.deathDate } : {}),
    ...(person.image ? { image: person.image } : {}),
    ...(person.sameAs.length ? { sameAs: person.sameAs } : {}),
  };
  const page = {
    '@context': 'https://schema.org',
    '@type': 'ProfilePage',
    '@id': `${url}#page`,
    url,
    name,
    description,
    inLanguage: languageTag(locale),
    isPartOf: { '@id': `${siteUrl}/#website` },
    mainEntity: about,
  };
  const breadcrumbs = {
    '@context': 'https://schema.org',
    '@type': 'BreadcrumbList',
    itemListElement: [
      { '@type': 'ListItem', position: 1, name: siteName, item: absoluteUrl(localizePath('/', locale)) },
      { '@type': 'ListItem', position: 2, name: 'People', item: absoluteUrl(localizePath('/people', locale)) },
      { '@type': 'ListItem', position: 3, name, item: url },
    ],
  };
  return [page, breadcrumbs];
}

// An all-day pin is a date, not an instant; its stored end is the day after
// its last day, so the last day is one before it.
function eventDate(iso: string, allDay?: boolean, isEnd = false): string {
  if (!allDay) {
    return iso;
  }
  const d = new Date(iso);
  if (isEnd) {
    d.setUTCDate(d.getUTCDate() - 1);
  }
  return d.toISOString().slice(0, 10);
}

// The site as an Organization with its logo: what Google shows beside an
// Article's publisher, and the entity answer engines credit for its pins.
function publisherJsonLd() {
  return {
    '@type': 'Organization',
    '@id': `${siteUrl}/#organization`,
    name: siteName,
    url: siteUrl,
    logo: { '@type': 'ImageObject', url: absoluteUrl('/apple-touch-icon.png'), width: 180, height: 180 },
  };
}

export function websiteJsonLd() {
  return [
    { '@context': 'https://schema.org', ...publisherJsonLd(), description: siteDescription },
    {
      '@context': 'https://schema.org',
      '@type': 'WebSite',
      '@id': `${siteUrl}/#website`,
      name: siteName,
      url: siteUrl,
      description: siteDescription,
      publisher: { '@id': `${siteUrl}/#organization` },
      potentialAction: {
        '@type': 'SearchAction',
        target: { '@type': 'EntryPoint', urlTemplate: `${siteUrl}/search?q={search_term_string}` },
        'query-input': 'required name=search_term_string',
      },
    },
  ];
}

// JSON for a <script type="application/ld+json">, with "<" escaped so a title
// containing "</script>" cannot end the tag early.
export function jsonLdString(data: unknown): string {
  return JSON.stringify(data).replace(/</g, '\\u003c');
}
