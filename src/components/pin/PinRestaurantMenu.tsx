import Anchor from '@/components/ui/Anchor';
import type { ReactNode } from 'react';
import { PreparedImage } from '@/components/ui/PreparedImage';
import { restaurantMenuAmount, restaurantMenuCategories, restaurantMenuState, restaurantDishImages, type RestaurantMenu, type RestaurantSpecial } from '@/lib/restaurantMenus';
import { menuNoteRating } from '@/lib/restaurantReviewRatings';
import { MenuItemReviews } from './MenuItemReviews';
import { RestaurantMenuTabs } from './RestaurantMenuTabs';
import { FoodPhotoStrip } from './MenuDishPhoto';
import styles from './RestaurantMenu.module.css';
import { restaurantMenuProfileFor } from '@/server/services/restaurantContent';

function SourceLink({ url, children }: { url: string; children: ReactNode }) {
  return <Anchor href={url} target="_blank" rel="noopener noreferrer" className={styles.source}>{children} <span aria-hidden="true">↗</span></Anchor>;
}

function MenuContent({ menu, pinId }: { menu: RestaurantMenu; pinId: number }) {
  const categories = restaurantMenuCategories(menu.items);
  const amount = (value: number) => restaurantMenuAmount(value, menu.currency);
  const categoryTabs = categories.map((category) => {
    const items = menu.items.filter((item) => (item.category || 'Menu') === category);
    const gallery = items.filter((item) => restaurantDishImages(item).length);
    return { label: category, content: <div className={styles.menuItems} tabIndex={0} aria-label={`${category} items`}>
      <section className={styles.category}>
        <div className={styles.categoryHeading}><h4 className={styles.categoryTitle}>{category}</h4><span className={styles.categoryCount} aria-label={`${items.length} items`}>{items.length.toString().padStart(2, '0')}</span></div>
        <dl>{items.map((item, index) => (
          <div key={`${item.name}-${index}`} className={styles.item}>
            <dt className={styles.dish}>
              <span className={styles.dishLine}><MenuItemReviews pinId={pinId} item={item} gallery={gallery}><span className={styles.dishName}>{item.name}</span></MenuItemReviews><span className={styles.leader} aria-hidden="true" /></span>
              {menuNoteRating(item.note).text ? <span className={styles.dishNote}>{menuNoteRating(item.note).text}</span> : null}
            </dt>
            <dd className={styles.price}>{item.price != null ? amount(item.price) : item.priceLabel || 'Price not published'}{item.iconic ? <span className={styles.iconicLabel}>Iconic</span> : null}</dd>
          </div>
        ))}</dl>
      </section>
    </div> };
  });
  return (
    <div>
      <div className={styles.menuHeading}>
        <h3 className={styles.menuTitle}>{menu.label}</h3>
        <SourceLink url={menu.documentUrl || menu.url}>Restaurant’s original menu</SourceLink>
      </div>
      {menu.note ? <p className={styles.note}>{menu.note}</p> : null}
      {menu.items.length ? <div className={styles.sections}>
        <RestaurantMenuTabs label={`${menu.label} sections`} tabs={categoryTabs} />
      </div> : null}
      {menu.pages?.length ? <div className={styles.documentPages}>
        <RestaurantMenuTabs label={`${menu.label} pages and sections`} tabs={menu.pages.map((page, index) => ({
          label: page.label || `Page ${index + 1}`,
          content: <PreparedImage src={page.src} width={page.width} height={page.height} sizes="(max-width: 760px) 100vw, 80vw" alt={`${menu.label} — ${page.label || `page ${index + 1} of ${menu.pages!.length}`}`} className={styles.documentPage} />,
        }))} />
      </div> : menu.documentUrl ? <div className={styles.documentLink}>
        <SourceLink url={menu.documentUrl}>View the full {menu.label.toLowerCase()} document</SourceLink>
        <p className={styles.note}>Open the restaurant’s published document to browse every page.</p>
      </div> : null}
    </div>
  );
}

function Special({ special }: { special: RestaurantSpecial }) {
  return (
    <article className={styles.offer}>
      <h4 className={styles.offerTitle}>{special.title}</h4>
      {special.schedule ? <p className={styles.schedule}>{special.schedule}</p> : null}
      <p className={styles.offerDescription}>{special.description}</p>
      {special.conditions?.length ? <ul className={styles.conditions}>{special.conditions.map((condition) => <li key={condition}>{condition}</li>)}</ul> : null}
      <div className={styles.offerSource}><SourceLink url={special.sourceUrl}>Offer details</SourceLink></div>
    </article>
  );
}

// Curated branch-specific information. Missing information is a verification
// gap, not a claim that a venue has no menu or offers.
export async function PinRestaurantMenu({
  pinId,
  sourceUrl,
  today,
  preloadedProfile,
}: {
  pinId: number;
  sourceUrl: string | null | undefined;
  today: string;
  preloadedProfile?: Awaited<ReturnType<typeof restaurantMenuProfileFor>>;
}) {
  const profile = preloadedProfile !== undefined ? preloadedProfile : await restaurantMenuProfileFor(sourceUrl);
  if (!profile) return null;
  const menus = profile.menus.filter((menu) => menu.items.length || menu.pages?.length || menu.coverage === 'link');
  if (!menus.length) return null;
  const { rescrapeCandidate, specials } = restaurantMenuState(profile, today);
  const lunch = specials.filter((special) => special.kind === 'lunch');
  const other = specials.filter((special) => special.kind === 'other');
  const checked = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${profile.checkedAt}T00:00:00Z`));
  const dishPhotos = [...new Map(menus.flatMap((menu) => menu.items.map((item) => ({ item, currency: menu.currency }))).filter(({ item }) => restaurantDishImages(item).length).map((entry) => [restaurantDishImages(entry.item)[0].src, entry])).values()];
  const tabs = menus.map((menu) => ({ label: menu.label, content: <MenuContent menu={menu} pinId={pinId} /> }));
  if (lunch.length || other.length) tabs.push({ label: 'Specials', content: <div>
    {lunch.length ? <>
      <h3 className={styles.menuTitle}>Lunch specials</h3>
      <div className={styles.offers}>{lunch.map((special) => <Special key={special.title} special={special} />)}</div>
      {profile.lunchNote ? <p className={styles.note}>{profile.lunchNote.text} <SourceLink url={profile.lunchNote.sourceUrl}>Lunch locations</SourceLink></p> : null}
    </> : null}
    {other.length ? <>
      <h3 className={styles.menuTitle}>Happy hour & other specials</h3>
      <div className={styles.offers}>{other.map((special) => <Special key={special.title} special={special} />)}</div>
    </> : null}
  </div> });
  return (
    <section id="restaurant-menu" aria-label="Menu and specials" lang="en" data-rescrape-candidate={rescrapeCandidate ? 'true' : undefined} className={styles.pane}>
      <div className={styles.header}>
        <div><p className={styles.eyebrow}>{profile.name}</p><h2 className={styles.title}>Menu & specials</h2></div>
        <span className={styles.checked}>Checked {checked}</span>
      </div>
      <div className={styles.body}>
        {dishPhotos.length ? <FoodPhotoStrip items={dishPhotos} pinId={pinId} /> : null}
        <RestaurantMenuTabs tabs={tabs} />
        <p className={styles.footer}>Prices use each menu’s currency. Times are local to the restaurant. Confirm availability before visiting.</p>
      </div>
    </section>
  );
}
