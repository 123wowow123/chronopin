import { I18nProvider } from './I18nProvider';
import { pickClientMessages, type MessageNamespace } from '@/lib/i18n/clientMessages';
import { getMessages } from '@/lib/i18n/messages';
import { getLocale } from '@/lib/i18n/server';

export async function I18nScope({
  namespaces,
  children,
}: {
  namespaces: readonly MessageNamespace[];
  children: React.ReactNode;
}) {
  const locale = await getLocale();
  const messages = await getMessages(locale);
  return (
    <I18nProvider locale={locale} messages={pickClientMessages(messages, namespaces)}>
      {children}
    </I18nProvider>
  );
}
