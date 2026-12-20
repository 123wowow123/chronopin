'use client';

import { useContext, useMemo } from 'react';
import { I18nContext } from '@/lib/client/i18n';
import type { Locale } from '@/lib/i18n/config';
import type { Messages } from '@/lib/i18n/translate';

function mergeMessages(base: Messages | undefined, extra: Partial<Messages>): Messages {
  if (!base) return extra as Messages;
  const merged: Record<string, unknown> = { ...(base as Record<string, unknown>) };
  for (const [key, val] of Object.entries(extra)) {
    const prev = merged[key];
    if (prev && typeof prev === 'object' && !Array.isArray(prev) && val && typeof val === 'object' && !Array.isArray(val)) {
      merged[key] = { ...(prev as Record<string, unknown>), ...(val as Record<string, unknown>) };
    } else if (val !== undefined) {
      merged[key] = val;
    }
  }
  return merged as Messages;
}

export function I18nProvider({
  locale,
  messages,
  children,
}: {
  locale: Locale;
  messages: Messages | Partial<Messages>;
  children: React.ReactNode;
}) {
  const parent = useContext(I18nContext);
  const value = useMemo(
    () => ({ locale, messages: mergeMessages(parent?.locale === locale ? parent.messages : undefined, messages) }),
    [locale, messages, parent],
  );
  return <I18nContext value={value}>{children}</I18nContext>;
}
