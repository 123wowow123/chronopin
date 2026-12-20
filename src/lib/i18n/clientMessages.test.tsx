import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { I18nProvider } from '@/components/I18nProvider';
import { useT } from '@/lib/client/i18n';
import { pickClientMessages, rootClientMessages } from './clientMessages';
import en from './messages/en';

function Probe() {
  const t = useT();
  return (
    <div>
      <span data-nav>{t('nav.createPin')}</span>
      <span data-music>{t('guides.music.continentNames.asia')}</span>
      <span data-form>{t('form.scrapeFailed')}</span>
      <span data-travel>{t('guides.travel.eyebrow')}</span>
    </div>
  );
}

describe('rootClientMessages & nested I18nProvider scoping', () => {
  it('trims server-only and route-scoped namespaces from rootClientMessages while retaining global shell keys', () => {
    const fullBytes = Buffer.byteLength(JSON.stringify(en));
    const trimmed = rootClientMessages(en);
    const trimmedBytes = Buffer.byteLength(JSON.stringify(trimmed));

    expect(trimmedBytes).toBeLessThan(fullBytes * 0.7);
    expect('predictions' in trimmed).toBe(false);
    expect('about' in trimmed).toBe(false);
    expect('legal' in trimmed).toBe(false);
    expect('form' in trimmed).toBe(false);
    expect(trimmed.nav).toEqual(en.nav);
    expect(trimmed.guides).toEqual({ music: en.guides.music });
    expect(trimmed.person).toEqual({ octagon: en.person.octagon });
  });

  it('deep-merges route-scoped namespaces inside a nested I18nProvider without dropping root namespaces', () => {
    const root = rootClientMessages(en);
    const scoped = pickClientMessages(en, ['form', 'guides']);
    const html = renderToStaticMarkup(
      <I18nProvider locale="en" messages={root}>
        <I18nProvider locale="en" messages={scoped}>
          <Probe />
        </I18nProvider>
      </I18nProvider>,
    );

    expect(html).toContain(en.nav.createPin);
    expect(html).toContain(en.guides.music.continentNames.asia);
    expect(html).toContain(en.form.scrapeFailed);
    expect(html).toContain(en.guides.travel.eyebrow);
  });
});
