'use client';

import Anchor from '@/components/ui/Anchor';
import Link from '@/components/ui/Link';
import { CardLike } from '@/components/pin/CardLike';
import type { TopRestaurant } from '@/lib/restaurants';
import { selectQueryTab, useQueryParam } from '@/lib/client/queryTabs';
import { pinPath } from '@/lib/seo';
import { AdFilledGrid } from './AdFilledGrid';
import type { GuidePages } from './PagedCardGrid';
import { RestaurantCardMenus } from './RestaurantOfferMenu';
import { RestaurantPhotoGallery } from './RestaurantPhotoGallery';
import styles from './RestaurantGuide.module.css';

// The Food courts tab: one sub-tab per court (?view=courts&court=slug), with the court's
// restaurants as tiles under it.
export function FoodCourtSection({ pages, pathname, mapHref }: { pages: GuidePages<TopRestaurant>; pathname: string; mapHref: string }) {
  const courts = pages.items;
  const wanted = useQueryParam('court');
  const court = courts.find((item) => item.slug === wanted) ?? courts[0];
  if (!court) return null;
  const details = pages.details[court.pinId];
  const courtHref = pinPath({ id: court.pinId, title: court.pinTitle });
  const stalls = court.stalls ?? [];
  const select = (slug: string) => (event: Parameters<ReturnType<typeof selectQueryTab>>[0]) => {
    // A guide opened by its #food-courts hash has no ?view= yet; keep this tab once the hash is dropped.
    const url = new URL(window.location.href);
    url.searchParams.set('view', 'courts');
    window.history.replaceState(null, '', url);
    selectQueryTab('court', slug)(event);
  };

  return <section id="food-courts" className={styles.section} aria-labelledby="food-courts-title">
    <div className={styles.sectionHeading}><div><h2 id="food-courts-title">Food courts <span>{pages.total.toString().padStart(2, '0')}</span></h2><p>Food courts and food halls with several kitchens under one roof.</p></div><Anchor href={mapHref}>Map ↗</Anchor></div>
    <nav className={styles.courtTabs} aria-label="Food court">
      {courts.map((item) => <Anchor key={item.slug} href={`${pathname}?view=courts&court=${encodeURIComponent(item.slug)}`} aria-current={item.slug === court.slug ? 'true' : undefined} onClick={select(item.slug)}>
        {/* eslint-disable-next-line @next/next/no-img-element -- already a sized blob thumbnail */}
        {item.image ? <img src={item.image} alt="" loading="lazy" /> : <i aria-hidden="true" />}
        <b>{item.name}{item.stalls?.length ? <span>{item.stalls.length}</span> : null}</b>
      </Anchor>)}
    </nav>
    <div className={styles.courtIntro}>
      <h3><Link href={courtHref}>{court.name}</Link></h3>
      <p className={styles.cardDescription}>{court.description}</p>
      <p className={styles.topAddress}>{court.address}</p>
      <div className={styles.topLinks}><Link href={courtHref}>View food court ↗</Link><Anchor href={court.websiteUrl} target="_blank" rel="noopener noreferrer">Visit website ↗</Anchor></div>
    </div>
    <p className={styles.topNote}>Vendors change and each stall may keep its own hours; check the food court’s own page before visiting. This is a Chronopin editorial selection, not an external award. Checked {new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${court.checkedAt}T00:00:00Z`))}.</p>
    {stalls.length ? <AdFilledGrid key={court.slug} complete cards={stalls.map((stall) => {
      const menu = details?.menus?.find((item) => item.label === stall.menuLabel);
      return <article key={stall.slug} className={styles.card}>
        <RestaurantPhotoGallery name={stall.name} href={courtHref} photos={[stall.image ? { src: stall.image, alt: stall.name, credit: stall.imageCredit } : undefined]} />
        <div className={styles.cardBody}>
          <p className={styles.cardMeta}>{court.name}<span aria-hidden="true">·</span>{stall.cuisine}</p>
          <h3><Link href={courtHref}>{stall.name}</Link></h3>
          <p className={styles.cardDescription}>{stall.description}</p>
          {menu && <RestaurantCardMenus pinId={court.pinId} menus={[menu]} restaurant={stall.name} />}
          <div className={styles.topLinks}><Link href={courtHref}>View food court ↗</Link>{stall.websiteUrl && <Anchor href={stall.websiteUrl} target="_blank" rel="noopener noreferrer">Stall page ↗</Anchor>}</div>
        </div>
      </article>;
    })} /> : <div className={styles.cardGrid}>
      <article className={styles.card}>
        <CardLike pin={{ id: court.pinId }} />
        <RestaurantPhotoGallery name={court.name} href={courtHref} photos={[court.image ? { src: court.image, alt: court.name, credit: court.imageCredit } : undefined, ...details?.photos ?? []]} />
        <div className={styles.cardBody}><h3><Link href={courtHref}>{court.name}</Link></h3><RestaurantCardMenus pinId={court.pinId} menus={details?.menus} restaurant={court.name} /></div>
      </article>
    </div>}
  </section>;
}
