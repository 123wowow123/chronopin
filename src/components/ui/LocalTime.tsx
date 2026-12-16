'use client';

import { dayKeyIn, daysAway, daysBetween, formatDayKey, formatPosted, formatStart } from '@/lib/format';
import { pinDayKey } from '@/lib/timeline';
import { useTimeZone } from '@/lib/client/timeZone';
import { Icon } from '@/components/ui/Icon';
import { RefineLink } from '@/components/pin/RefineLink';
import { useT } from '@/lib/client/i18n';

// A date shown in the viewer's own time zone, with the instant in datetime
// for machines. With dateOnly the time moves to the hover title, and with
// 'phone' it does so only below sm, where the line it sits in is already
// wrapping and the time of day is the least of what it says. With search it
// links to the pins posted the same day (posted:, the viewer's day).
export function PostedTime({ value, serverTimeZone, dateOnly, search }: { value: string; serverTimeZone: string; dateOnly?: boolean | 'phone'; search?: boolean }) {
  const timeZone = useTimeZone(serverTimeZone);
  const t = useT();
  const full = formatPosted(value, timeZone, {}, t.locale);
  const dayOnly = formatPosted(value, timeZone, { dateOnly: true }, t.locale);
  const titled = t('time.postedAt', { time: full });
  // Only one of the pair is ever laid out, so a screen reader reads one.
  const time =
    dateOnly === 'phone' ? (
      <>
        <time dateTime={value} title={titled} className="sm:hidden">
          {dayOnly}
        </time>
        <time dateTime={value} className="max-sm:hidden">
          {full}
        </time>
      </>
    ) : (
      <time dateTime={value} title={dateOnly ? titled : undefined}>
        {dateOnly ? dayOnly : full}
      </time>
    );
  if (!search) return time;
  const day = dayKeyIn(value, timeZone);
  return (
    <RefineLink field="posted" value={day} className="text-inherit hover:text-link hover:no-underline" title={t('time.showPostedOn', { date: formatDayKey(day, t.locale) })}>
      {time}
    </RefineLink>
  );
}

export function StartTime({
  pin,
  serverTimeZone,
  allDaySuffix,
  search,
}: {
  pin: { utcStartDateTime: string; utcEndDateTime?: string | null; allDay?: boolean; allDayStated?: boolean; dateConfidence?: string | null };
  serverTimeZone: string;
  // Prints "- All day", but only where the source said so (formatStart).
  allDaySuffix?: boolean;
  // Links to the pins starting the same day (date:, the day shown here).
  search?: boolean;
}) {
  const timeZone = useTimeZone(serverTimeZone);
  const t = useT();
  // A clock time read in UTC - a crawler's, or a first visit's before the
  // browser's zone takes over - says so: an answer engine quoting "11:40PM"
  // bare would give an 08:40 KST exam the day before. All-day dates are days.
  const zone = timeZone === 'UTC' && !pin.allDay ? ' UTC' : '';
  const time = (
    <time dateTime={pin.utcStartDateTime}>
      {formatStart(pin, timeZone, { allDaySuffix }, t.locale)}
      {zone}
    </time>
  );
  if (!search) return time;
  const day = pinDayKey(pin, timeZone);
  return (
    <RefineLink field="date" value={day} className="text-inherit hover:text-link hover:no-underline" title={t('time.showOn', { date: formatDayKey(day, t.locale) })}>
      {time}
    </RefineLink>
  );
}

// Past pins in the map's past colour, future ones in its future colour, today in the timeline's amber.
const DISTANCE_CLASS = {
  past: 'bg-past/12 text-past ring-past/30',
  future: 'bg-future/12 text-future ring-future/30',
  today: 'bg-tag-today/15 text-warning-soft ring-tag-today/30',
};

// "3 days ago", "in 5 days" or "Today" beside a card's start date, away from
// the timeline, where no day tag says so. The title keeps the exact days.
export function StartDistance({ pin, todayKey, serverTimeZone }: { pin: { utcStartDateTime: string; allDay?: boolean }; todayKey: string; serverTimeZone: string }) {
  const timeZone = useTimeZone(serverTimeZone);
  const t = useT();
  const day = pinDayKey(pin, timeZone);
  const days = daysBetween(todayKey, day);
  const count = Math.abs(days);
  return (
    <span
      className={`inline-flex items-center gap-1 rounded-full px-2 py-px text-[11px] font-semibold whitespace-nowrap tabular-nums ring-1 ring-inset ${DISTANCE_CLASS[days > 0 ? 'future' : days < 0 ? 'past' : 'today']}`}
      title={days ? t(days > 0 ? 'time.daysFromNow' : 'time.daysAgo', { count }) : undefined}
    >
      <Icon name="clock" className="size-3" />
      {daysAway(todayKey, day, t.locale)}
    </span>
  );
}
