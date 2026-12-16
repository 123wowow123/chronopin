'use client';

import Anchor from '@/components/ui/Anchor';
import { ReplyKind } from './ReplyKind';
import Link from '@/components/ui/Link';
import { useRouter } from '@/lib/client/navigation';
import { useEffect, useMemo, useRef, useState } from 'react';
import { formatDay } from '@/components/pin/DateRanges';
import { PinCard } from '@/components/pin/PinCard';
import { PinRatings } from '@/components/pin/PinRatings';
import { PinAwards } from '@/components/pin/PinAwards';
import { Icon } from '@/components/ui/Icon';
import { blobUrl } from '@/lib/appConfig';
import { CATEGORIES } from '@/lib/categories';
import { api, ApiError, isEmailUnverified } from '@/lib/client/api';
import { safeHtmlInBrowser } from '@/lib/client/sanitize';
import { useSession } from '@/lib/client/session';
import { useTimeZone } from '@/lib/client/timeZone';
import { isLowConfidence } from '@/lib/dateClaims';
import { compareDayKeys, dayKeyIn } from '@/lib/format';
import {
  applyScrape,
  dateInputValue,
  dayKeyFromInput,
  EMPTY_FORM,
  eraOf,
  type Era,
  formDates,
  formToPin,
  pinToForm,
  type PinFormValues,
  type ReferenceFormValues,
  type ScrapedPin,
} from '@/lib/pinForm';
import { pinConfidence, pinEvidence } from '@/lib/referenceConfidence';
import { pinPath } from '@/lib/seo';
import { expireSavedPin } from '@/server/services/cacheActions';
import { EPISODE_STATUSES } from '@/lib/types';
import type { CardPin, MediumJson, PinJson } from '@/lib/types';
import { DuplicatePrompt, type DuplicateMatch } from './DuplicatePrompt';
import { PageEntriesPanel } from './PageEntriesPanel';
import { RichTextEditor } from './RichTextEditor';
import { PinSourceWikis } from './PinSourceWikis';
import { useT } from '@/lib/client/i18n';
import { INTL_LOCALES } from '@/lib/i18n/config';
import { categoryLabel } from '@/lib/i18n/labels';

const CONFIDENCE_LEVELS = ['confirmed', 'scheduled', 'estimated', 'delayed', 'unknown', 'cancelled'];

const inputClass = 'field';
const labelClass = 'field-label';

// A day with its era. <input type="date"> has no BC, so the year is typed as
// written ("2561") and AD or BC is picked beside it; value is a day key.
function DayInput({ id, label, value, onChange, required, min }: { id: string; label: string; value: string; onChange: (key: string) => void; required?: boolean; min?: string }) {
  const t = useT();
  // The era picked before a date is typed; once typed, the date carries its own.
  const [blankEra, setBlankEra] = useState<Era>('AD');
  const era = value ? eraOf(value) : blankEra;
  return (
    <>
      <input id={id} type="date" required={required} min={min} className={`${inputClass} min-w-[9.75rem] flex-1`} value={dateInputValue(value)} onChange={(e) => onChange(dayKeyFromInput(e.target.value, era))} />
      <select
        aria-label={t('form.era', { label })}
        className={`${inputClass} w-auto shrink-0`}
        value={era}
        onChange={(e) => {
          const next = e.target.value as Era;
          setBlankEra(next);
          if (value) onChange(dayKeyFromInput(dateInputValue(value), next));
        }}
      >
        <option value="AD">{t('form.ad')}</option>
        <option value="BC">{t('form.bc')}</option>
      </select>
    </>
  );
}

// The draft as the duplicate check sees it, or '' when it has too little to check.
function duplicateCheckKey(values: PinFormValues) {
  const start = formDates(values).dates.utcStartDateTime;
  return values.title.trim() && start ? JSON.stringify([values.title.trim(), values.sourceUrl.trim(), start, values.parentId ?? 0]) : '';
}

// A draft the quick form (./QuickPinForm.tsx) read but could not post on its
// own, handed over to be finished by hand: its values, the page's dated
// entries, the pin it follows on from, and why it needs the author.
export type PinDraft = {
  values: PinFormValues;
  entries?: ScrapedPin['entries'];
  respondTo?: Pick<PinJson, 'id' | 'title'>;
  notice?: string;
};

// Create, edit or respond to a pin. Pasting a source URL reads the page and
// fills in whatever the author has not already typed. A new pin that looks
// already pinned is held back while the author picks what to do instead.
export function PinForm({
  mode,
  pin,
  respondTo: respondToProp,
  draft,
}: {
  mode: 'create' | 'edit' | 'respond';
  pin?: PinJson;
  respondTo?: PinJson;
  draft?: PinDraft;
}) {
  const router = useRouter();
  const { user, isAdmin } = useSession();
  const t = useT();
  const [values, setValues] = useState<PinFormValues>(() =>
    pin ? pinToForm(pin) : (draft?.values ?? { ...EMPTY_FORM, parentId: respondToProp?.id }),
  );
  // Set by the page for /respond/:id, or by picking "Respond to it instead".
  const [respondTo, setRespondTo] = useState<Pick<PinJson, 'id' | 'title'> | undefined>(respondToProp ?? draft?.respondTo);
  const [matches, setMatches] = useState<DuplicateMatch[] | null>(null);
  const checked = useRef<{ key: string; matches: DuplicateMatch[] }>({ key: '', matches: [] });
  // The draft the author chose to post despite its matches.
  const postAnyway = useRef('');
  const formRef = useRef<HTMLFormElement>(null);
  const [scraping, setScraping] = useState(false);
  const [scrapeError, setScrapeError] = useState('');
  // A release-notes or changelog page's dated entries, to pin one by one.
  const [entries, setEntries] = useState<ScrapedPin['entries']>(draft?.entries);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [duplicateOf, setDuplicateOf] = useState<Pick<PinJson, 'id' | 'title'> | null>(null);
  const [companies, setCompanies] = useState<{ id: number; name: string }[]>([]);
  const [showAdvanced, setShowAdvanced] = useState(mode === 'edit');
  const timeZone = useTimeZone('');

  useEffect(() => {
    api
      .get<{ id: number; name: string }[]>('/api/companies')
      .then(setCompanies)
      .catch(() => {});
  }, []);

  const set = <K extends keyof PinFormValues>(key: K, value: PinFormValues[K]) => setValues((v) => ({ ...v, [key]: value }));

  // Existing pins the draft would duplicate; nothing when editing, when the
  // draft lacks a title or start, or when the check fails (it only advises).
  async function findMatches(draft: PinFormValues): Promise<DuplicateMatch[]> {
    const key = duplicateCheckKey(draft);
    if (mode === 'edit' || !key) return [];
    if (key === checked.current.key) return checked.current.matches;
    const params = new URLSearchParams({ title: draft.title.trim(), sourceUrl: draft.sourceUrl.trim(), start: formDates(draft).dates.utcStartDateTime! });
    if (draft.parentId) params.set('exclude', String(draft.parentId));
    try {
      const found = await api.get<DuplicateMatch[]>(`/api/pins/duplicates?${params}`);
      checked.current = { key, matches: found };
      return found;
    } catch {
      return [];
    }
  }

  function respondInstead(parent: Pick<PinJson, 'id' | 'title'>) {
    setRespondTo(parent);
    set('parentId', parent.id);
    setMatches(null);
    setError('');
  }

  function stopResponding() {
    setRespondTo(undefined);
    set('parentId', null);
  }

  function submitAnyway() {
    postAnyway.current = duplicateCheckKey(values);
    setMatches(null);
    formRef.current?.requestSubmit();
  }

  // A paste and the blur after it would otherwise read the page twice.
  const lastScraped = useRef(draft?.values.sourceUrl.trim() ?? '');
  async function scrape(url: string, { onlyMedia = false } = {}) {
    if (!/^https?:\/\//i.test(url.trim())) return;
    if (!onlyMedia && mode !== 'edit' && lastScraped.current === url.trim()) return;
    lastScraped.current = url.trim();
    setScraping(true);
    setScrapeError('');
    try {
      const scraped = await api.get<ScrapedPin>(`/api/scrape?url=${encodeURIComponent(url.trim())}`);
      setValues((v) => (onlyMedia ? applyScrape(v, { media: scraped.media }) : applyScrape(v, scraped)));
      // A later season is posted as a response to the earlier one's pin,
      // unless the author already picked what this responds to.
      if (!onlyMedia && mode === 'create' && !respondTo && scraped.respondTo) respondInstead(scraped.respondTo);
      if (!onlyMedia && mode === 'create') setEntries(scraped.entries);
      // Warn as soon as the page is read rather than after the author has
      // finished the form. (A paste fires before the field holds the URL.)
      if (!onlyMedia && mode !== 'edit') {
        const found = await findMatches(applyScrape({ ...values, sourceUrl: url.trim() }, scraped));
        if (found.length) setMatches(found);
      }
    } catch (err) {
      setScrapeError(err instanceof ApiError ? t('form.scrapeFailedStatus', { status: err.status }) : t('form.scrapeFailed'));
    } finally {
      setScraping(false);
    }
  }

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    setError('');
    setDuplicateOf(null);
    if (!values.title.trim()) return setError(t('form.titleRequired'));
    if (!values.startDate) return setError(t('form.startRequired'));
    if (!values.sourceUrl.trim() && mode !== 'edit') return setError(t('form.sourceRequired'));
    if (values.priceCurrency && !/^[A-Za-z]{3}$/.test(values.priceCurrency)) return setError(t('form.currencyInvalid'));
    for (const r of values.references) {
      if (!r.url.trim() && !r.title.trim() && !r.confidence) continue;
      if (!/^https?:\/\//i.test(r.url.trim())) return setError(t('form.referenceLink'));
      const confidence = Number(r.confidence);
      if (r.confidence.trim() === '' || isNaN(confidence) || confidence < 0 || confidence > 100) return setError(t('form.referenceConfidence'));
      if (r.startDate && r.endDate && compareDayKeys(r.endDate, r.startDate) < 0) return setError(t('form.referenceDates'));
    }

    setSaving(true);
    const key = duplicateCheckKey(values);
    if (mode !== 'edit' && key !== postAnyway.current) {
      const found = await findMatches(values);
      if (found.length) {
        setMatches(found);
        setSaving(false);
        return;
      }
    }
    setMatches(null);
    try {
      const body = formToPin(values);
      const saved = mode === 'edit' ? await api.put<PinJson>(`/api/pins/${values.id}`, body) : await api.post<PinJson>('/api/pins', body);
      // The API's own invalidation lands just after its response; waiting for
      // this one means the pin page shows the save, not the copy before it.
      await expireSavedPin(saved.id);
      router.push(pinPath(saved));
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) {
        setError(err.message);
        setDuplicateOf((err.body as { pin?: Pick<PinJson, 'id' | 'title'> } | null)?.pin ?? null);
      } else {
        setError(isEmailUnverified(err) ? t('verifyEmail.required') : err instanceof ApiError && err.status === 403 ? t('form.ownPinsOnly') : t('form.saveFailed'));
      }
      setSaving(false);
    }
  }

  const preview = useMemo<CardPin>(() => {
    const body = formToPin(values);
    return {
      ...body,
      id: values.id ?? 0,
      title: body.title || t('form.previewTitle'),
      utcStartDateTime: body.utcStartDateTime || '',
      utcCreatedDateTime: pin?.utcCreatedDateTime,
      user: user ? { id: user.id, userName: user.userName, pictureUrl: user.pictureUrl } : undefined,
      media: body.media,
      safeDescription: safeHtmlInBrowser(values.description),
    } as unknown as CardPin;
  }, [values, user, pin?.utcCreatedDateTime, t]);

  const picked = useMemo(() => formDates(values), [values]);
  const hasExtras = !!(values.media.length || values.extraMedia.length || values.stocks.length || values.awards.length || values.ratings.length);

  const title = mode === 'edit' ? t('form.editPin') : respondTo ? t('form.respondPin') : t('form.createPin');

  return (
    <form ref={formRef} onSubmit={submit} className="mx-auto grid max-w-6xl gap-8 px-4 py-6 lg:grid-cols-[1fr_420px]" noValidate>
      <fieldset disabled={saving} className="min-w-0 space-y-4">
        <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
        {draft?.notice ? <p className="rounded-lg bg-link/10 px-3 py-2 text-sm text-muted ring-1 ring-link/20 ring-inset">{draft.notice}</p> : null}

        {respondTo ? (
          <div>
            <span className={labelClass}>{t('form.respondingTo')}</span>
            <Link href={pinPath(respondTo)}>{respondTo.title}</Link>
            {respondToProp ? null : (
              <button type="button" className="btn btn-ghost btn-sm ms-2" onClick={stopResponding}>
                {t('form.postAsNew')}
              </button>
            )}
            {mode !== 'edit' && values.parentId ? <ReplyKind sideNote={!!values.subthread} onChange={(next) => set('subthread', next)} className="mt-3" /> : null}
          </div>
        ) : null}

        <Section title={t('form.sectionPin')}>
        <div>
          <label htmlFor="sourceUrl" className={labelClass}>
            {t('form.sourceUrl')} {scraping ? <span className="font-normal text-subtle">({t('form.analyzing')})</span> : null}
          </label>
          <div className="flex gap-2">
            <input
              id="sourceUrl"
              type="url"
              required={mode !== 'edit'}
              placeholder="https://www.example.com"
              className={inputClass}
              value={values.sourceUrl}
              onChange={(e) => set('sourceUrl', e.target.value)}
              onBlur={(e) => mode !== 'edit' && !values.title && scrape(e.target.value)}
              onPaste={(e) => mode !== 'edit' && scrape(e.clipboardData.getData('text'))}
            />
            {values.sourceUrl ? (
              <Anchor href={values.sourceUrl} target="_blank" rel="noopener" className="inline-flex items-center gap-1 self-center text-sm whitespace-nowrap">
                {t('form.openLink')}
                <Icon name="external" className="size-3" />
              </Anchor>
            ) : null}
          </div>
          {scrapeError ? <p className="mt-1 text-sm text-warning">{scrapeError}</p> : null}
          {entries?.list.length ? (
            <PageEntriesPanel
              key={values.sourceUrl}
              pageTitle={entries.pageTitle}
              entries={entries.list}
              shared={() => {
                const { company, companyWikiUrl, categories, stocks, tags, address, latitude, longitude } = formToPin(values);
                return { company, companyWikiUrl, categories, stocks, tags, address, latitude, longitude };
              }}
            />
          ) : null}
          {mode === 'edit' ? (
            <div className="mt-2 flex gap-2">
              <button type="button" className="btn btn-sm btn-secondary" onClick={() => scrape(values.sourceUrl)} disabled={scraping}>
                {t('form.scrape')}
              </button>
              <button type="button" className="btn btn-sm btn-secondary" onClick={() => scrape(values.sourceUrl, { onlyMedia: true })} disabled={scraping}>
                {t('form.scrapeImage')}
              </button>
            </div>
          ) : null}
        </div>

        <div>
          <label htmlFor="title" className={labelClass}>
            {t('form.title')}
          </label>
          <input id="title" required maxLength={180} className={inputClass} value={values.title} onChange={(e) => set('title', e.target.value)} placeholder={t('form.titlePlaceholder')} />
        </div>

        <div>
          <span className={labelClass}>{t('form.content')}</span>
          <RichTextEditor value={values.description} onChange={(html) => set('description', html)} />
        </div>
        </Section>

        <Section title={t('form.sectionWhen')}>
        <div className="grid gap-3 sm:grid-cols-2">
          <div>
            <label htmlFor="startDate" className={labelClass}>
              {t('form.start')}
            </label>
            {/* Wraps, so a time too wide to sit beside the date and its era takes the next line. */}
            <div className="flex flex-wrap gap-2">
              <DayInput id="startDate" label={t('form.start')} required value={values.startDate} onChange={(key) => set('startDate', key)} />
              {!values.allDay ? <input aria-label={t('form.startTime')} type="time" step={900} className={`${inputClass} min-w-28 flex-1`} value={values.startTime} onChange={(e) => set('startTime', e.target.value)} /> : null}
            </div>
          </div>
          <div>
            <label htmlFor="endDate" className={labelClass}>
              {t('form.end')} <span className="font-normal text-subtle">({t('form.optional')})</span>
            </label>
            <div className="flex flex-wrap gap-2">
              <DayInput
                id="endDate"
                label={t('form.end')}
                // The browser compares min as a plain AD date, so only while both are AD.
                min={eraOf(values.startDate) === 'AD' && eraOf(values.endDate) === 'AD' ? values.startDate : undefined}
                value={values.endDate}
                onChange={(key) => set('endDate', key)}
              />
              {!values.allDay ? <input aria-label={t('form.endTime')} type="time" step={900} className={`${inputClass} min-w-28 flex-1`} value={values.endTime} onChange={(e) => set('endTime', e.target.value)} /> : null}
            </div>
          </div>
        </div>
        <div className="flex justify-between text-sm">
          <button type="button" className="text-link hover:underline" onClick={() => set('allDay', !values.allDay)}>
            {values.allDay ? t('form.addTime') : t('form.removeTime')}
          </button>
          <span className="text-subtle">{values.allDay ? t('form.allDay') : timeZone}</span>
        </div>
        {/* Only a pin whose source called it an all-day event is labelled one
            on the pin page; every other dateless pin is simply missing a time. */}
        {values.allDay ? (
          <label className="flex items-center gap-2 text-sm text-subtle">
            <input type="checkbox" checked={values.allDayStated} onChange={(e) => set('allDayStated', e.target.checked)} />
            {t('form.allDayStated')}
          </label>
        ) : null}
        {picked.overridden ? <OverriddenDates picked={picked} allDay={values.allDay} /> : null}
        </Section>

        <Section title={t('form.sectionClassify')}>
        <div className="grid gap-3 sm:grid-cols-2">
          <div>
            <label htmlFor="category" className={labelClass}>
              {t('form.categories')}
            </label>
            {/* Any number, the main one first: each is one of the pin's
                tags, and the tag cloud's top groups. */}
            {values.categories.length ? (
              <ul className="mb-2 flex flex-wrap gap-1.5" aria-label={t('form.categories')}>
                {values.categories.map((c, index) => (
                  <li key={c} className="inline-flex items-center gap-1 rounded-full bg-raised py-0.5 pe-1 ps-2.5 text-sm text-ink ring-1 ring-line ring-inset">
                    {categoryLabel(t, c)}
                    {index === 0 && values.categories.length > 1 ? <span className="text-xs text-subtle">{t('form.main')}</span> : null}
                    <button
                      type="button"
                      onClick={() => set('categories', values.categories.filter((other) => other !== c))}
                      className="flex rounded-full p-0.5 text-subtle hover:bg-raised-2 hover:text-ink"
                      aria-label={t('search.removeItem', { name: categoryLabel(t, c) })}
                    >
                      <Icon name="close" className="size-3.5" />
                    </button>
                  </li>
                ))}
              </ul>
            ) : null}
            <select
              id="category"
              className={inputClass}
              value=""
              onChange={(e) => e.target.value && set('categories', [...values.categories, e.target.value])}
            >
              <option value="">{values.categories.length ? t('form.addAnother') : t('form.addCategory')}</option>
              {CATEGORIES.filter((c) => !values.categories.includes(c)).map((c) => (
                <option key={c} value={c}>
                  {categoryLabel(t, c)}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label htmlFor="company" className={labelClass}>
              {t('form.company')}
            </label>
            <input id="company" list="company-options" className={inputClass} value={values.company} onChange={(e) => set('company', e.target.value)} placeholder={t('form.companyPlaceholder')} />
            <datalist id="company-options">
              {companies.map((c) => (
                <option key={c.id} value={c.name} />
              ))}
            </datalist>
          </div>
        </div>

        <div>
          <label htmlFor="tags" className={labelClass}>
            {t('form.tags')}
          </label>
          <input
            id="tags"
            className={inputClass}
            value={values.tags}
            onChange={(e) => set('tags', e.target.value)}
            placeholder={t('form.tagsPlaceholder')}
            aria-describedby="tags-hint"
          />
          <p id="tags-hint" className="mt-1 text-xs text-subtle">
            {t('form.tagsHint')}
          </p>
        </div>
        </Section>

        <Section title={t('form.sectionCost')}>
        <div>
          <label htmlFor="price" className={labelClass}>
            {t('form.cost')}
          </label>
          <div className="flex gap-2">
            <input aria-label={t('form.currency')} maxLength={3} placeholder="USD" className={`${inputClass} w-20 uppercase`} value={values.priceCurrency} onChange={(e) => set('priceCurrency', e.target.value.toUpperCase())} />
            <input id="price" type="number" step="0.01" placeholder={t('form.costPlaceholder')} className={inputClass} value={values.price} onChange={(e) => set('price', e.target.value)} />
            {[
              ['K', 1e3],
              ['M', 1e6],
              ['B', 1e9],
              ['T', 1e12],
            ].map(([label, factor]) => (
              <button
                key={label}
                type="button"
                className="btn btn-secondary px-3"
                onClick={() => set('price', values.price ? String(Number(values.price) * (factor as number)) : '')}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div>
          <span className={labelClass}>{t('form.whereToBuy')}</span>
          {values.merchants.map((merchant, index) => (
            <div key={index} className="mb-2 grid grid-cols-[6rem_1fr_2fr_auto] gap-2">
              <input
                aria-label={t('form.merchantPrice')}
                type="number"
                step="0.01"
                placeholder={t('form.price')}
                className={inputClass}
                value={merchant.price ?? ''}
                onChange={(e) => set('merchants', values.merchants.map((m, i) => (i === index ? { ...m, price: e.target.value === '' ? undefined : Number(e.target.value) } : m)))}
              />
              <input
                aria-label={t('form.merchantLabel')}
                placeholder="Amazon"
                className={inputClass}
                value={merchant.label ?? ''}
                onChange={(e) => set('merchants', values.merchants.map((m, i) => (i === index ? { ...m, label: e.target.value } : m)))}
              />
              <input
                aria-label={t('form.merchantUrl')}
                type="url"
                placeholder="https://www.merchant.com/…"
                className={inputClass}
                value={merchant.url ?? ''}
                onChange={(e) => set('merchants', values.merchants.map((m, i) => (i === index ? { ...m, url: e.target.value } : m)))}
              />
              <button type="button" aria-label={t('form.removeMerchant')} className="rounded-lg px-2 text-subtle hover:bg-red-500/10 hover:text-danger" onClick={() => set('merchants', values.merchants.filter((_, i) => i !== index))}>
                ✕
              </button>
            </div>
          ))}
          <button type="button" className="btn btn-sm btn-ghost -ms-2 text-link" onClick={() => set('merchants', [...values.merchants, { label: '', url: '' }])}>
            {t('form.addMerchant')}
          </button>
        </div>
        </Section>

        <ReferencesEditor
          references={values.references}
          source={{ sourceUrl: values.sourceUrl, dateConfidence: values.dateConfidence, utcCreatedDateTime: pin?.utcCreatedDateTime }}
          onChange={(references) => set('references', references)}
        />

        {isAdmin && mode === 'edit' && pin && <PinSourceWikis pinId={pin.id} />}

        <details open={showAdvanced} onToggle={(e) => setShowAdvanced((e.target as HTMLDetailsElement).open)} className="group surface p-4">
          <summary className="flex cursor-pointer list-none items-center gap-2 text-sm font-medium text-muted hover:text-ink [&::-webkit-details-marker]:hidden">
            <Icon name="chevron" className="size-4 -rotate-90 text-subtle transition-transform group-open:rotate-0 rtl:rotate-90 rtl:group-open:rotate-0" />
            {t('form.advanced')}
          </summary>
          <div className="mt-3 space-y-3">
            <div>
              <label htmlFor="address" className={labelClass}>
                {t('form.place')}
              </label>
              <input id="address" className={inputClass} value={values.address} onChange={(e) => set('address', e.target.value)} placeholder={t('form.placePlaceholder')} />
            </div>
            <div className="grid grid-cols-2 gap-2">
              <input aria-label={t('form.latitude')} type="number" step="any" min={-90} max={90} placeholder={t('form.latitude')} className={inputClass} value={values.latitude} onChange={(e) => set('latitude', e.target.value)} />
              <input aria-label={t('form.longitude')} type="number" step="any" min={-180} max={180} placeholder={t('form.longitude')} className={inputClass} value={values.longitude} onChange={(e) => set('longitude', e.target.value)} />
            </div>
            <div className="grid gap-2 sm:grid-cols-[13rem_1fr]">
              <select aria-label={t('form.dateConfidence')} className={inputClass} value={values.dateConfidence} onChange={(e) => set('dateConfidence', e.target.value)}>
                <option value="">{t('form.dateConfidence')}</option>
                {CONFIDENCE_LEVELS.map((level) => (
                  <option key={level} value={level}>
                    {t.dynamic(`dateConfidence.${level}.label`, level).toLowerCase()}
                  </option>
                ))}
              </select>
              <input aria-label={t('form.why')} placeholder={t('form.whyPlaceholder')} className={inputClass} value={values.dateConfidenceReasoning} onChange={(e) => set('dateConfidenceReasoning', e.target.value)} />
            </div>
            {/* The day first promised, for a pin whose start has slipped: the
                delay is measured from it to the pin's start (src/lib/delay.ts). */}
            {values.dateConfidence === 'delayed' || values.originalStartDate ? (
              <div className="grid gap-2 sm:grid-cols-[13rem_1fr]">
                <input aria-label={t('form.originallyDue')} title={t('form.originallyDueTitle')} type="date" className={inputClass} value={values.originalStartDate} onChange={(e) => set('originalStartDate', e.target.value)} />
                <input aria-label={t('form.delayLength')} placeholder={t('form.delayPlaceholder')} className={inputClass} value={values.delayReasoning} onChange={(e) => set('delayReasoning', e.target.value)} />
              </div>
            ) : null}
            {/* How many episodes an episodic work has, and what that number
                counts (scripts/db/schema/0047_pin_episodes.sql). */}
            <div className="grid gap-2 sm:grid-cols-[13rem_1fr]">
              <input
                aria-label={t('form.episodeCount')}
                title={t('form.episodeCountTitle')}
                type="number"
                min={1}
                step={1}
                placeholder={t('form.episodeCount')}
                className={inputClass}
                value={values.episodeCount}
                onChange={(e) => set('episodeCount', e.target.value)}
              />
              <select aria-label={t('form.episodeStatus')} className={inputClass} value={values.episodeStatus} onChange={(e) => set('episodeStatus', e.target.value)} disabled={!values.episodeCount}>
                <option value="">{t('form.episodeStatus')}</option>
                {EPISODE_STATUSES.map((status) => (
                  <option key={status} value={status}>
                    {t.dynamic(`form.episodeStatus${status[0].toUpperCase()}${status.slice(1)}`, status)}
                  </option>
                ))}
              </select>
            </div>
            {/* The product a shop would list, which the pin page's buy
                buttons search for (src/lib/shopping.ts). */}
            <input
              aria-label={t('form.productName')}
              title={t('form.productNameTitle')}
              placeholder={t('form.productName')}
              className={inputClass}
              value={values.productName}
              onChange={(e) => set('productName', e.target.value)}
            />
            <div>
              <label htmlFor="summary" className={labelClass}>
                {t('form.keyPoints')}
              </label>
              <p className="mb-1 text-xs text-subtle">
                {t.rich('form.citeHint', { code: () => <code>{'<cite data-ref="its link"></cite>'}</code> })}
              </p>
              <textarea id="summary" rows={5} className={`${inputClass} font-mono text-xs`} value={values.longFormSummary} onChange={(e) => set('longFormSummary', e.target.value)} />
            </div>
          </div>
        </details>

        {hasExtras ? (
        <Section title={t('form.sectionMedia')}>
        {values.media.length ? (
          <div>
            <div className="mb-2 flex items-center justify-between">
              <span className={labelClass}>{t('form.headingImage')}</span>
              <label className="flex items-center gap-2 text-sm">
                <input type="checkbox" checked={values.useMedia} onChange={(e) => set('useMedia', e.target.checked)} />
                {t('form.useHeadingImage')}
              </label>
            </div>
            <ul className="grid grid-cols-2 gap-2 sm:grid-cols-3">
              {values.media.map((medium, index) => (
                <li key={medium.originalUrl ?? index}>
                  <MediaChoice medium={medium} selected={medium.originalUrl === values.selectedMedia?.originalUrl} onSelect={() => set('selectedMedia', medium)} />
                </li>
              ))}
            </ul>
          </div>
        ) : null}

        {values.extraMedia.length ? (
          <div>
            <span className={labelClass}>{t('form.alsoSaved')}</span>
            <ul className="mt-1 space-y-1 text-sm">
              {values.extraMedia.map((medium, index) => (
                <li key={medium.originalUrl ?? index} className="flex items-center justify-between gap-3">
                  {mediumPreview(medium) ? (
                    // eslint-disable-next-line @next/next/no-img-element -- stills on YouTube's image host
                    <img src={mediumPreview(medium)} alt="" className="aspect-video w-20 shrink-0 rounded object-cover" referrerPolicy="no-referrer" />
                  ) : null}
                  <span className="min-w-0 flex-1 truncate text-muted">
                    {String(medium.type) === '3' ? t('media.video') : String(medium.type) === '2' ? t('media.tweet') : t('form.picture')}
                    {medium.authorName ? ` ${t('form.fromAuthor', { name: medium.authorName })}` : ''}
                    {medium.originalUrl === values.selectedMedia?.originalUrl && values.useMedia ? ` (${t('form.heading')})` : ''}
                  </span>
                  <button type="button" className="shrink-0 text-xs text-link hover:underline" onClick={() => set('extraMedia', values.extraMedia.filter((m) => m !== medium))}>
                    {t('common.remove')}
                  </button>
                </li>
              ))}
            </ul>
          </div>
        ) : null}

        {values.stocks.length ? (
          <div>
            <span className={labelClass}>{t('form.stockTickers')}</span>
            <p className="mt-0.5 text-xs text-subtle">{t('form.stockHint')}</p>
            <ul className="mt-1 flex flex-wrap gap-1.5">
              {values.stocks.map((stock) => (
                <li key={stock.symbol} className="inline-flex items-center gap-1 rounded-full bg-raised px-2.5 py-1 text-xs ring-1 ring-line" title={stock.note ?? undefined}>
                  <span className="font-semibold">{stock.symbol}</span>
                  <span className="text-subtle">{t(`stocks.relations.${stock.relation}`).toLowerCase()}</span>
                  <button
                    type="button"
                    aria-label={t('form.leaveOut', { symbol: stock.symbol })}
                    onClick={() => setValues((v) => ({ ...v, stocks: v.stocks.filter((s) => s.symbol !== stock.symbol) }))}
                    className="ms-0.5 text-subtle hover:text-ink"
                  >
                    <Icon name="close" className="size-3" />
                  </button>
                </li>
              ))}
            </ul>
          </div>
        ) : null}

        {values.awards.length ? <PinAwards awards={values.awards} /> : null}

        {values.ratings.length ? (
          <div>
            <span className={labelClass}>{t('ratings.heading')}</span>
            <PinRatings ratings={values.ratings} className="mt-1" />
          </div>
        ) : null}

        </Section>
        ) : null}

        {matches?.length ? <DuplicatePrompt matches={matches} draft={values} onRespond={respondInstead} onPostAnyway={submitAnyway} /> : null}
        {error ? (
          <p role="alert" className="rounded-lg bg-red-500/10 px-3 py-2 text-sm text-danger-soft ring-1 ring-red-500/20 ring-inset">
            {error}
            {duplicateOf ? (
              <>
                {' '}
                <Link href={pinPath(duplicateOf)} className="underline">
                  {t('form.viewPin', { title: duplicateOf.title || t('form.thatPin') })}
                </Link>
              </>
            ) : null}
          </p>
        ) : null}
        <div className="sticky bottom-3 z-10 flex justify-end gap-2 rounded-xl border border-line bg-panel/95 p-3 shadow-lg backdrop-blur">
          <button type="button" onClick={() => router.back()} className="btn btn-secondary">
            {t('common.cancel')}
          </button>
          <button type="submit" className="btn btn-primary px-6" disabled={saving}>
            {saving ? t('common.saving') : t('form.submit')}
          </button>
        </div>
      </fieldset>

      <aside className="lg:sticky lg:top-[64px] lg:self-start">
        <span className={labelClass}>{t('form.preview')}</span>
        <PinCard pin={preview} serverTimeZone="UTC" />
      </aside>
    </form>
  );
}

// A titled card, so a long form reads as a few steps rather than one list.
function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="surface space-y-4 p-4">
      <h2 className="text-xs font-semibold tracking-wide text-subtle uppercase">{title}</h2>
      {children}
    </section>
  );
}

function ReferencesEditor({
  references,
  source,
  onChange,
}: {
  references: ReferenceFormValues[];
  source: Pick<PinJson, 'sourceUrl' | 'dateConfidence' | 'utcCreatedDateTime'>;
  onChange: (references: ReferenceFormValues[]) => void;
}) {
  const t = useT();
  const { locale } = t;
  const update = (index: number, patch: Partial<ReferenceFormValues>) => onChange(references.map((r, i) => (i === index ? { ...r, ...patch } : r)));
  const overall = pinConfidence(
    pinEvidence({
      ...source,
      references: references
        .filter((r) => r.url.trim() && r.confidence.trim() !== '' && !isNaN(Number(r.confidence)))
        .map((r) => ({ ...r, url: r.url.trim(), confidence: Number(r.confidence) })),
    }),
  );
  return (
    <div>
      <span className={labelClass}>
        {t('references.heading')}{' '}
        <span className="font-normal text-subtle">
          ({overall !== undefined ? t('form.overallConfidence', { percent: overall }) : t('form.furtherEvidence')})
        </span>
      </span>
      {references.map((reference, index) => {
        // Only the link is editable: the rest is what the page was assessed as
        // saying, and comes from the scrape rather than being typed.
        const facts = [
          reference.title,
          reference.confidence && t('form.refConfidence', { percent: reference.confidence }),
          reference.publishedDate && t('form.refPublished', { date: formatDay(reference.publishedDate, locale) }),
          reference.startDate && t('form.refStarts', { date: formatDay(reference.startDate, locale) }),
          reference.endDate && t('form.refEnds', { date: formatDay(reference.endDate, locale) }),
          reference.addedByUserName && t('form.refAddedBy', { name: reference.addedByUserName }),
        ].filter(Boolean);
        return (
          <div key={index} className="mb-3">
            <div className="flex gap-2">
              <input aria-label={t('form.referenceUrl')} type="url" placeholder="https://…" className={inputClass} value={reference.url} onChange={(e) => update(index, { url: e.target.value })} />
              <button type="button" aria-label={t('form.removeReference')} className="rounded-lg px-2 text-subtle hover:bg-red-500/10 hover:text-danger" onClick={() => onChange(references.filter((_, i) => i !== index))}>
                ✕
              </button>
            </div>
            {facts.length > 0 && <p className="mt-1 text-xs text-subtle">{facts.join(' · ')}</p>}
            {reference.reasoning && <p className="mt-1 text-xs text-subtle">{reference.reasoning}</p>}
          </div>
        );
      })}
    </div>
  );
}


function hostOf(url: string) {
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return url;
  }
}

// What the pin is saved with when a more confident reference's dates win over
// the ones typed above (which stay as the source's dates).
function OverriddenDates({ picked, allDay }: { picked: ReturnType<typeof formDates>; allDay: boolean }) {
  const t = useT();
  const { utcStartDateTime: start, utcEndDateTime: end } = picked.dates;
  if (!start) return null;
  const when = (value: string, isEnd = false) =>
    allDay
      ? formatDay(dayKeyIn(new Date(value).getTime() - (isEnd ? 86400000 : 0), 'UTC'), t.locale)
      : new Intl.DateTimeFormat(INTL_LOCALES[t.locale], { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(value));
  const by = [picked.startFrom && ['start', picked.startFrom], picked.endFrom && ['end', picked.endFrom]].filter(Boolean) as [string, { url: string; confidence: number }][];
  return (
    <p className="-mt-2 rounded-lg bg-link/10 px-3 py-2 text-sm text-muted ring-1 ring-link/20 ring-inset">
      {t('form.savedAs')} <span className="font-medium text-ink">{when(start)}{end ? ` – ${when(end, true)}` : ''}</span>
      {by.length ? (
        <>
          {' '}
          {t('form.fromMostConfident')}{' '}
          {by.map(([side, r], i) => (
            <span key={side}>
              {i ? ` ${t('form.and')} ` : ''}
              {side === 'start' ? t('form.sideStart') : t('form.sideEnd')} ({hostOf(r.url)}, {r.confidence}%{isLowConfidence(r.confidence) ? <span className="text-warning-soft"> - {t('dateRanges.lowConfidence').toLowerCase()}</span> : null})
            </span>
          ))}
        </>
      ) : null}
      . {t('form.datesKept')}
    </p>
  );
}

// A picture for a medium in the form: its thumb, the image itself, or a
// YouTube video's still, so the author can see which video will be saved.
function mediumPreview(medium: MediumJson): string | undefined {
  if (medium.thumbName) return blobUrl(medium.thumbName);
  if (String(medium.type) === '1') return medium.originalUrl;
  const id = String(medium.type) === '3' ? medium.originalUrl?.match(/\/embed\/([\w-]{6,})/)?.[1] : undefined;
  return id ? `https://i.ytimg.com/vi/${id}/hqdefault.jpg` : undefined;
}

function MediaChoice({ medium, selected, onSelect }: { medium: MediumJson; selected: boolean; onSelect: () => void }) {
  const t = useT();
  const src = medium.thumbName ? blobUrl(medium.thumbName) : medium.originalUrl;
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-pressed={selected}
      className={`block w-full overflow-hidden rounded-lg ring-2 transition-shadow ${selected ? 'ring-link' : 'ring-transparent hover:ring-raised-2'}`}
      title={medium.originalWidth ? `${medium.originalWidth} × ${medium.originalHeight}` : undefined}
    >
      {String(medium.type) === '1' && src ? (
        // eslint-disable-next-line @next/next/no-img-element -- candidate images on arbitrary hosts
        <img src={src} alt="" className="aspect-video w-full object-cover" referrerPolicy="no-referrer" />
      ) : (
        <span className="flex aspect-video items-center justify-center bg-raised text-sm text-ink">{String(medium.type) === '2' ? t('media.tweet') : t('media.video')}</span>
      )}
    </button>
  );
}
