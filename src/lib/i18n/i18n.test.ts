import { describe, expect, it } from 'vitest';
import { dateFormat, daysAway, formatDayKey, formatPosted, formatStart, timespan } from '../format';
import { spanLabel } from '../postedSpan';
import { INTL_LOCALES, isRtl, languageAlternates, languageTag, localizePath, negotiateLocale, splitLocale, LOCALES } from './config';
import de from './messages/de';
import en from './messages/en';
import es from './messages/es';
import fr from './messages/fr';
import hi from './messages/hi';
import ar from './messages/ar';
import indonesian from './messages/id';
import italian from './messages/it';
import ja from './messages/ja';
import ko from './messages/ko';
import ms from './messages/ms';
import pt from './messages/pt';
import ru from './messages/ru';
import th from './messages/th';
import vi from './messages/vi';
import zh from './messages/zh';
import { CATEGORIES, slugify } from '../categories';
import { createTranslator, type Messages } from './translate';
import { markerLabel } from './labels';
import { SITE_KINDS } from '../siteShape';

describe('splitLocale', () => {
  it('reads the language prefix off a path', () => {
    expect(splitLocale('/es/map')).toEqual({ locale: 'es', path: '/map' });
    expect(splitLocale('/ja')).toEqual({ locale: 'ja', path: '/' });
    expect(splitLocale('/map')).toEqual({ locale: null, path: '/map' });
    // Two letters that are not a language, and a longer first segment.
    expect(splitLocale('/xx/map')).toEqual({ locale: null, path: '/xx/map' });
    expect(splitLocale('/english')).toEqual({ locale: null, path: '/english' });
  });
});

describe('isRtl', () => {
  it('marks Arabic as right to left, and no other site language', () => {
    expect(LOCALES.filter(isRtl)).toEqual(['ar']);
  });
});

describe('localizePath', () => {
  it('prefixes app pages outside English', () => {
    expect(localizePath('/map', 'es')).toBe('/es/map');
    expect(localizePath('/', 'fr')).toBe('/fr');
    expect(localizePath('/?pin=3', 'de')).toBe('/de?pin=3');
    expect(localizePath('/search?q=a', 'ja')).toBe('/ja/search?q=a');
  });

  it('leaves English, other sites, routes and prefixed paths alone', () => {
    expect(localizePath('/map', 'en')).toBe('/map');
    expect(localizePath('https://example.com/x', 'es')).toBe('https://example.com/x');
    expect(localizePath('//example.com/x', 'es')).toBe('//example.com/x');
    expect(localizePath('/api/pins', 'es')).toBe('/api/pins');
    expect(localizePath('/logout?referrer=/', 'es')).toBe('/logout?referrer=/');
    expect(localizePath('/zh/map', 'es')).toBe('/zh/map');
    expect(localizePath('#comments', 'es')).toBe('#comments');
  });
});

describe('negotiateLocale', () => {
  it('picks the best supported language by quality', () => {
    expect(negotiateLocale('fr-CA,fr;q=0.9,en;q=0.8')).toBe('fr');
    expect(negotiateLocale('nl-NL,es;q=0.5')).toBe('es');
    // Brazilian and European Portuguese both get the site's Portuguese.
    expect(negotiateLocale('pt-PT,en;q=0.5')).toBe('pt');
    expect(negotiateLocale('en;q=0.4,ja;q=0.9')).toBe('ja');
    expect(negotiateLocale('ms-MY,en;q=0.5')).toBe('ms');
    expect(negotiateLocale('vi-VN,en;q=0.5')).toBe('vi');
    expect(negotiateLocale('id-ID,en;q=0.5')).toBe('id');
    expect(negotiateLocale('zh-Hans-CN')).toBe('zh');
  });

  it('answers null for nothing supported, or no header', () => {
    expect(negotiateLocale('nl-NL,sv')).toBeNull();
    expect(negotiateLocale('de;q=0')).toBeNull();
    expect(negotiateLocale('ja,zh-CN;q=0.8,en;q=0.5', ['en', 'zh'])).toBe('zh');
    expect(negotiateLocale(null)).toBeNull();
  });
});

describe('languageAlternates', () => {
  it('gives the canonical path in the language and every hreflang', () => {
    const links = languageAlternates('/pin/1/x', 'es');
    expect(links.canonical).toBe('/es/pin/1/x');
    expect(links.languages?.['en-US']).toBe('/pin/1/x');
    expect(links.languages?.['zh-CN']).toBe('/zh/pin/1/x');
    expect(links.languages?.['x-default']).toBe('/pin/1/x');
  });

  it('names Thai without the calendar Intl formats it with', () => {
    expect(INTL_LOCALES.th).toBe('th-u-ca-gregory');
    expect(languageTag('th')).toBe('th');
    expect(languageTag('pt')).toBe('pt-BR');
    expect(languageAlternates('/map', 'th').languages?.th).toBe('/th/map');
  });

  it('lists only the languages offered', () => {
    const links = languageAlternates('/pin/1/x', 'zh', ['zh']);
    expect(links.canonical).toBe('/zh/pin/1/x');
    expect(Object.keys(links.languages ?? {})).toEqual(['en-US', 'zh-CN', 'x-default']);
  });

  it('lists no other languages while none are offered', () => {
    expect(languageAlternates('/pin/1/x', 'en', [])).toEqual({ canonical: '/pin/1/x' });
  });
});

describe('createTranslator', () => {
  it('prints a year without a thousands separator', () => {
    expect(createTranslator(en, 'en')('onThisDay.headline', { year: 2017 })).toBe('In 2017:');
    expect(createTranslator(de, 'de')('onThisDay.headline', { year: 2017 })).toContain('2017');
  });

  it('fills slots and formats numbers in the language', () => {
    expect(createTranslator(en, 'en')('pin.views', { count: 1234 })).toBe('1,234 views');
    expect(createTranslator(de, 'de')('pin.views', { count: 1234 })).toBe('1.234 Aufrufe');
  });

  it('picks plural forms by the language rules', () => {
    const t = createTranslator(en, 'en');
    expect(t('pin.views', { count: 1 })).toBe('1 view');
    expect(t('pin.views', { count: 0 })).toBe('0 views');
    // French counts 0 as singular.
    expect(createTranslator(fr, 'fr')('pin.views', { count: 0 })).toBe('0 vue');
    // Arabic uses all six categories: 0, 1, 2, 3-10, 11-99, 100.
    const arabic = createTranslator(ar, 'ar');
    expect(new Set([0, 1, 2, 3, 11, 100].map((count) => arabic('pin.views', { count }))).size).toBe(6);
    // Russian: one (1, 21), few (2-4, 22), many (5-20, 0).
    const russian = createTranslator(ru, 'ru');
    expect([1, 2, 5, 21, 22, 0].map((count) => russian('pin.views', { count }))).toEqual([
      '1 просмотр', '2 просмотра', '5 просмотров', '21 просмотр', '22 просмотра', '0 просмотров',
    ]);
    // Japanese has one form, written as a plain string.
    expect(createTranslator(ja, 'ja')('pin.views', { count: 3 })).toBe('3 回表示');
  });

  it('answers the key for a missing message, and a fallback for a dynamic one', () => {
    const t = createTranslator(en, 'en');
    expect(t.dynamic('categories.astronomy', 'x')).toBe('Astronomy');
    expect(t.dynamic('categories.not-a-category', 'Custom tag')).toBe('Custom tag');
    // A namespace of labels is not a plural message.
    expect(t.has('categories')).toBe(false);
  });
});

describe('formatting in other languages', () => {
  it('orders numeric dates the language way', () => {
    expect(formatDayKey('2026-09-14', 'en')).toBe('09/14/2026');
    expect(formatDayKey('2026-09-14', 'es')).toBe('14/09/2026');
    expect(formatDayKey('2026-09-14', 'de')).toBe('14.09.2026');
    expect(formatDayKey('2026-09-14', 'ja')).toBe('2026/09/14');
    expect(formatDayKey('-2560-01-01', 'fr')).toBe('01/01/2561 av. J.-C.');
    expect(formatDayKey('2026-09-14', 'hi')).toBe('14/09/2026');
    expect(formatDayKey('-2560-01-01', 'hi')).toBe('01/01/2561 ई.पू.');
    expect(formatDayKey('-2560-01-01', 'ar')).toBe('01/01/2561 ق.م');
    expect(formatDayKey('2026-09-14', 'ru')).toBe('14.09.2026');
    expect(formatDayKey('2026-09-14', 'th')).toBe('14/09/2026');
  });

  it('writes Thai years in the Gregorian calendar, not the Buddhist one', () => {
    const day = dateFormat(INTL_LOCALES.th, { year: 'numeric', month: 'short', day: 'numeric', timeZone: 'UTC' });
    expect(day.format(new Date('2026-09-14T00:00:00Z'))).toContain('2026');
  });

  it('words start dates and countdowns', () => {
    const pin = { utcStartDateTime: '2026-09-14T00:00:00.000Z', allDay: true };
    expect(formatStart({ ...pin, allDayStated: true }, 'UTC', { allDaySuffix: true }, 'es')).toBe('Empieza el 14/09/2026 - Todo el día');
    // Without the source's word for it the label is left off, in every language.
    expect(formatStart(pin, 'UTC', { allDaySuffix: true }, 'es')).toBe('Empieza el 14/09/2026');
    expect(formatStart(pin, 'UTC', {}, 'zh')).toBe('开始于 2026/09/14');
    expect(formatStart(pin, 'UTC', {}, 'hi')).toBe('14/09/2026 से शुरू');
    expect(formatStart(pin, 'UTC', {}, 'ar')).toMatch(/^يبدأ في /);
    expect(formatStart(pin, 'UTC', {}, 'it')).toBe('Inizia il 14/09/2026');
    expect(formatStart(pin, 'UTC', {}, 'pt')).toBe('Começa em 14/09/2026');
    expect(formatStart(pin, 'UTC', {}, 'ms')).toBe('Bermula 14/09/2026');
    expect(formatStart(pin, 'UTC', {}, 'vi')).toBe('Bắt đầu 14/09/2026');
    expect(formatStart(pin, 'UTC', {}, 'id')).toBe('Mulai 14/09/2026');
    // A run of days is worded as a span, not as a start.
    const span = { ...pin, utcEndDateTime: '2026-09-17T00:00:00.000Z' };
    expect(formatStart(span, 'UTC', {}, 'fr')).toBe('Du 14/09/2026 au 16/09/2026');
    expect(formatStart(span, 'UTC', {}, 'ja')).toBe('2026/09/14〜2026/09/16');
    expect(timespan('2026-09-14', '2026-09-14', 'd', 'de')).toBe('Heute');
    expect(timespan('2026-09-14', '2026-09-19', 'd', 'es')).toBe('5 días');
    expect(daysAway('2026-09-14', '2026-09-11', 'fr')).toBe('il y a 3 jours');
    expect(formatPosted('2026-09-12T21:02:00.000Z', 'UTC', {}, 'de')).toBe('12.09.2026 um 21:02');
    expect(spanLabel(null, 'ja')).toBe('すべて');
    expect(spanLabel('5d', 'es')).toBe('5 días');
  });
});

// Every translation keeps the English message's {slots} and <tags>: a slot
// lost or renamed prints as its braces, and a lost tag loses its link.
describe('dictionaries', () => {
  const others: Record<string, Messages> = { es, fr, de, ja, ko, zh, hi, ar, th, it: italian, ru, pt, ms, vi, id: indonesian };

  function leaves(node: unknown, prefix = ''): [string, string][] {
    if (typeof node === 'string') return [[prefix, node]];
    return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leaves(v, prefix ? `${prefix}.${k}` : k));
  }
  const tokens = (text: string) => [...new Set([...text.matchAll(/\{(\w+)\}|<(\w+)>/g)].map((m) => m[0]))].sort();

  // A plural message's forms may differ (French "Dernier jour" drops {count}), so
  // slots are compared message by message, by the union of each side's forms.
  function messages(tree: unknown): Map<string, string> {
    const out = new Map<string, string>();
    for (const [key, text] of leaves(tree)) {
      const message = key.replace(/\.(zero|one|two|few|many|other)$/, '');
      out.set(message, `${out.get(message) ?? ''} ${text}`);
    }
    return out;
  }

  const english = messages(en);
  it.each(Object.keys(others))('%s keeps the slots and tags of every English message', (locale) => {
    const translated = messages(others[locale]);
    const problems: string[] = [];
    for (const [key, text] of english) {
      const theirs = translated.get(key);
      if (theirs === undefined) {
        problems.push(`${key}: missing`);
        continue;
      }
      // {count} may be left out of a singular or a counter word; tags and other slots may not.
      const want = tokens(text).filter((t) => t !== '{count}');
      const have = tokens(theirs).filter((t) => t !== '{count}');
      if (want.join() !== have.join()) problems.push(`${key}: ${want.join(' ')} != ${have.join(' ')}`);
    }
    expect(problems).toEqual([]);
  });

  it('names every mapped shape kind in all 16 languages', () => {
    for (const dictionary of [en, ...Object.values(others)]) {
      for (const kind of SITE_KINDS) expect((dictionary.pin.siteKey as Record<string, unknown>)[kind]).toEqual(expect.any(String));
    }
  });

  it('covers every supported language', () => {
    expect(Object.keys(others).sort()).toEqual(LOCALES.filter((l) => l !== 'en').sort());
  });
});

// The category list and the dictionaries are two lists that have to agree, and
// the type system only half-checks it: Shape<typeof en> requires of the other
// languages whatever en declares, so a category added to categories.ts and to
// no dictionary at all is required of nobody. It would render as its raw
// English name in every language, silently. A rename is worse: the old key
// stays behind in all six files, tsc stays happy, and every language falls back
// to English. These assertions are what actually holds the two lists together.
describe('category labels', () => {
  const dictionaries: Record<string, Messages> = { en, es, fr, de, ja, zh };
  const labels = (m: Messages) => (m as unknown as { categories: Record<string, string> }).categories;

  it.each(Object.keys(dictionaries))('%s names every category', (locale) => {
    const theirs = labels(dictionaries[locale]);
    const missing = CATEGORIES.filter((category) => typeof theirs[slugify(category)] !== 'string');
    expect(missing).toEqual([]);
  });

  it.each(Object.keys(dictionaries))('%s has no label for a category that no longer exists', (locale) => {
    const slugs = new Set(CATEGORIES.map(slugify));
    const stale = Object.keys(labels(dictionaries[locale])).filter((slug) => !slugs.has(slug));
    expect(stale).toEqual([]);
  });

  // English is the category's own name, so a renamed category cannot leave a
  // stale English label behind that quietly disagrees with the list.
  it('English repeats the category name exactly', () => {
    const theirs = labels(en);
    const wrong = CATEGORIES.filter((category) => theirs[slugify(category)] !== category);
    expect(wrong).toEqual([]);
  });
});

describe('marker labels', () => {
  it('reads a holiday or astronomy marker by its English title, apostrophes and dots included', () => {
    const t = createTranslator(zh as Messages, 'zh', en as Messages);
    expect(['Yom Kippur', 'Fall Equinoxes', "New Year's Day", 'Martin Luther King Jr. Day'].map((title) => markerLabel(t, title))).toEqual([
      '赎罪日',
      '秋分',
      '元旦',
      '马丁·路德·金纪念日',
    ]);
  });

  it('keeps a title the dictionaries lack', () => {
    expect(markerLabel(createTranslator(zh as Messages, 'zh', en as Messages), 'Leap Day')).toBe('Leap Day');
  });

  it('names every marker in English under its own title', () => {
    const t = createTranslator(en as Messages, 'en');
    for (const title of Object.values(en.markers)) expect(markerLabel(t, title)).toBe(title);
  });
});
