import type { Metadata } from 'next';
import { connection } from 'next/server';
import { Suspense } from 'react';
import { ProductsView } from '@/components/products/ProductsView';
import { I18nScope } from '@/components/I18nScope';
import { siteName } from '@/lib/appConfig';
import { hasQueryParam, NOINDEX_FOLLOW } from '@/lib/seo';
import { alternates, getT } from '@/lib/i18n/server';
import type { Translator } from '@/lib/i18n/translate';
import { MIN_INDEXED_PRODUCTS } from '@/lib/products';
import { productShelves, productYears, type ProductShelf } from '@/server/services/products';
import { siteCardImages } from '@/server/services/shareCard';

// The page's words are in the messages (guides.products); the product names
// and the store buttons are the pins' own.
type Props = { searchParams: Promise<{ year?: string }> };

// The year shown by default is the newest one on the shelves (last year's until
// a new product is out), so the words are made per request, not once at load.
const newestYear = (shelves: ProductShelf[]) => {
  const now = new Date().getUTCFullYear();
  const years = shelves.flatMap((s) => s.pins.map((p) => new Date(p.utcStartDateTime).getUTCFullYear()));
  return years.length ? Math.min(now, Math.max(...years)) : now;
};

const words = (t: Translator, year: number) => ({
  title: t('guides.products.title', { year }),
  description: t('guides.products.description', { year, site: siteName }),
});

// ?year=2025 is an earlier year's tab; anything else is the default view.
async function view(searchParams: Props['searchParams'], locale: Translator['locale']) {
  const [params, latest, years] = await Promise.all([searchParams, productShelves(locale), productYears()]);
  const current = newestYear(latest);
  const past = years.filter((y) => y < current).slice(0, 5);
  const picked = past.find((y) => String(y) === params.year) ?? null;
  const shelves = picked ? await productShelves(locale, picked) : latest;
  const tabs = [current, ...past].map((y) => ({ year: y, href: y === current ? '/products' : `/products?year=${y}`, active: y === (picked ?? current) }));
  return { shelves, year: picked ?? current, tabs, params };
}

export async function generateMetadata({ searchParams }: Props): Promise<Metadata> {
  await connection();
  const t = await getT();
  const { shelves, year, params } = await view(searchParams, t.locale);
  const { title: TITLE, description: DESCRIPTION } = words(t, year);
  const images = await siteCardImages();
  const links = await alternates('/products');
  const thin = shelves.flatMap((s) => s.pins).length < MIN_INDEXED_PRODUCTS;
  return {
    title: TITLE,
    description: DESCRIPTION,
    ...(hasQueryParam(params, ['year']) ? NOINDEX_FOLLOW : { alternates: links, ...(thin ? { robots: { index: false, follow: true } } : {}) }),
    openGraph: { type: 'website', siteName, url: links.canonical, title: `${TITLE} · ${siteName}`, description: DESCRIPTION, images },
    twitter: { card: 'summary_large_image', title: `${TITLE} · ${siteName}`, description: DESCRIPTION, images: images.map((i) => i.url) },
  };
}

export default function ProductsPage({ searchParams }: Props) {
  return (
    <Suspense fallback={<div className="mx-auto h-[70vh] max-w-7xl animate-pulse rounded-xl bg-panel" aria-busy="true" />}>
      <I18nScope namespaces={['guides']}>
        <Products searchParams={searchParams} />
      </I18nScope>
    </Suspense>
  );
}

async function Products({ searchParams }: Props) {
  await connection();
  const t = await getT();
  const { shelves, year, tabs } = await view(searchParams, t.locale);
  const { title, description } = words(t, year);
  // Keyed so the shelf tabs start over when the year changes.
  return <ProductsView key={year} shelves={shelves} title={title} description={description} years={tabs} />;
}
