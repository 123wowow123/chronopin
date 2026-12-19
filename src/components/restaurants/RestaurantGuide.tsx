'use client';

import Anchor from '@/components/ui/Anchor';
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { Icon } from '@/components/ui/Icon';
import Link from '@/components/ui/Link';
import { CardLike } from '@/components/pin/CardLike';
import { RESTAURANT_COUNTRIES, RESTAURANT_REGIONS, openingGroup, type Restaurant, type OpeningGroup, type TopRestaurant } from '@/lib/restaurants';
import type { ScheduledRestaurantOffer } from '@/lib/restaurantOffers';
import { guidePageHref, type GuideItem, type GuidePage, type GuideSummary, type GuideView } from '@/lib/restaurantGuide';
import { pinPath } from '@/lib/seo';
import styles from './RestaurantGuide.module.css';
import { AvailableRestaurantOffers } from './AvailableRestaurantOffers';
import { RestaurantPhotoGallery } from './RestaurantPhotoGallery';
import { RestaurantCardMenus } from './RestaurantOfferMenu';
import { restaurantDistance, type RestaurantDetails } from '@/lib/restaurantSort';
import { formatDistance } from '@/lib/distance';
import { usesImperial } from '@/lib/weather';
import { usePathname } from '@/lib/client/navigation';
import { queryTabHref, selectQueryTab, useQueryParam } from '@/lib/client/queryTabs';
import { RestaurantControls, RestaurantSortNote, useRestaurantSort } from './RestaurantControls';
import { LandingMark } from '@/components/ui/LandingMark';
import { CityGuideLink } from './CityGuideLink';
import { PagedCardGrid, useGuidePages, type GuidePages } from './PagedCardGrid';
import { FoodCourtSection } from './FoodCourtSection';

type Props = {
  summary: GuideSummary;
  // The view a ?view= URL asked for, shown until the reader picks another.
  initialView: GuideView;
  // The first page of the view the guide opens on, by guideKey; the rest is fetched.
  initialPages: Record<string, GuidePage<GuideItem>>;
  availableRegionSlugs: string[];
  region: { name: string; state: string; slug: string; country: string; latitude: number; longitude: number };
  today: string;
  previewSnapshot: boolean;
  timeZone: string;
};

const VIEWS = [
  { key: 'discounts', label: 'Specials', mobileLabel: 'Specials', hash: '#available-now' },
  { key: 'upcoming', label: 'Coming soon', mobileLabel: 'Soon', hash: '#upcoming' },
  { key: 'new', label: 'Just opened', mobileLabel: 'New', hash: '#new' },
  { key: 'top', label: 'Top restaurants', mobileLabel: 'Top', hash: '#top-restaurants' },
  { key: 'iconic', label: 'Iconic dishes', mobileLabel: 'Iconic', hash: '#iconic-dishes' },
  { key: 'trucks', label: 'Food trucks', mobileLabel: 'Trucks', hash: '#food-trucks' },
  { key: 'courts', label: 'Food courts', mobileLabel: 'Courts', hash: '#food-courts' },
] as const;

function subscribeToHash(listener: () => void) {
  window.addEventListener('hashchange', listener);
  window.addEventListener('popstate', listener);
  return () => {
    window.removeEventListener('hashchange', listener);
    window.removeEventListener('popstate', listener);
  };
}
const currentHash = () => window.location.hash;
const serverHash = () => '';

export function RestaurantGuide({ summary, initialView, initialPages, availableRegionSlugs, region, today, previewSnapshot, timeZone }: Props) {
  const pathname = usePathname();
  const recentSort = useRestaurantSort('Restaurants', 'rating', region);
  const topSort = useRestaurantSort('Restaurants', 'rating', region);
  const upcomingSort = useRestaurantSort('Restaurants', 'opening-date', region);
  const hash = useSyncExternalStore(subscribeToHash, currentHash, serverHash);
  const queryView = useQueryParam('view');
  const [selectedNeighborhood, setNeighborhood] = useState('all');
  const [search, setSearch] = useState('');
  const [searchTerm, setSearchTerm] = useState('');
  useEffect(() => { const timer = setTimeout(() => setSearchTerm(search.trim()), 250); return () => clearTimeout(timer); }, [search]);
  const availableRegions = RESTAURANT_REGIONS.filter((city) => availableRegionSlugs.includes(city.slug));
  const countries = RESTAURANT_COUNTRIES.filter((country) => availableRegions.some((city) => city.country === country));
  const selectedCountry = countries.find((country) => country === region.country) ?? countries[0];
  const countryNav = useRef<HTMLElement>(null);
  const cityNav = useRef<HTMLElement>(null);
  const viewNav = useRef<HTMLElement>(null);
  const countryRegions = availableRegions.filter((city) => city.country === selectedCountry);
  // States keep first-seen order, which follows the west-to-east city order.
  const states: string[] = [...new Set(countryRegions.map((city) => city.state))];
  const selectedState = states.includes(region.state) ? region.state : states[0];
  const cities = countryRegions.filter((city) => city.state === selectedState);
  const stateNav = useRef<HTMLElement>(null);
  const { counts } = summary;
  const views = VIEWS.filter((view) => counts[view.key] > 0);
  // Empty tabs stay hidden; old links fall back to a populated view.
  const status: GuideView = views.find((view) => view.key === queryView)?.key ?? views.find((view) => view.hash === hash || (view.key === 'discounts' && hash === '#next-specials'))?.key ?? views.find((view) => view.key === initialView)?.key ?? views[0]?.key ?? 'upcoming';
  const truck = status === 'trucks';
  const court = status === 'courts';
  const iconic = status === 'iconic';
  // Top restaurants, Iconic dishes, Food trucks and Food courts share the same card list.
  const top = status === 'top' || iconic || truck || court;
  const discounts = status === 'discounts';
  const neighborhoods = summary.neighborhoods[status];
  const neighborhood = neighborhoods.includes(selectedNeighborhood) ? selectedNeighborhood : 'all';
  const featured = summary.featured;
  const establishedOnly = counts.upcoming + counts.new === 0 && counts.top > 0;
  const featuredTop = !featured ? summary.featuredTop ?? Object.values(initialPages).flatMap((page) => page.items).find((item): item is TopRestaurant => 'pinId' in item && Boolean(item.image)) : undefined;
  const selectedSort = top ? topSort : status === 'upcoming' ? upcomingSort : recentSort;
  const pages = useGuidePages<Restaurant | TopRestaurant>(discounts ? null : { region: region.slug, view: status, neighborhood, sort: selectedSort.sort, origin: selectedSort.origin, reverse: selectedSort.reverse, q: searchTerm }, initialPages as Record<string, GuidePage<Restaurant | TopRestaurant>>);
  const selectedMapParams = new URLSearchParams({ show: 'restaurants', fit: 'results', past: 'all', future: 'all', q: `pin:${pages.ids.join(',')}`, returnTo: queryTabHref(pathname, 'view', status) });
  const shown = pages.total;
  const href = (restaurant: Restaurant) => pinPath(restaurant);
  const reset = () => { setNeighborhood('all'); setSearch(''); setSearchTerm(''); };

  useEffect(() => {
    const nav = countryNav.current;
    const selected = nav?.querySelector<HTMLElement>('[aria-current="location"]');
    if (nav && selected) nav.scrollLeft = selected.offsetLeft - (nav.clientWidth - selected.clientWidth) / 2;
  }, [selectedCountry]);

  useEffect(() => {
    const nav = stateNav.current;
    const selected = nav?.querySelector<HTMLElement>('[aria-current="location"]');
    if (nav && selected) nav.scrollLeft = selected.offsetLeft - (nav.clientWidth - selected.clientWidth) / 2;
  }, [selectedState]);

  useEffect(() => {
    const revealSelected = () => {
      const nav = cityNav.current;
      const selected = nav?.querySelector<HTMLElement>('[aria-current="page"]');
      if (nav) nav.scrollLeft = selected ? selected.offsetLeft - (nav.clientWidth - selected.clientWidth) / 2 : 0;
    };
    revealSelected();
    window.addEventListener('resize', revealSelected);
    return () => window.removeEventListener('resize', revealSelected);
  }, [region.slug, selectedCountry, selectedState]);

  useEffect(() => {
    const revealSelected = () => {
      const nav = viewNav.current;
      const selected = nav?.querySelector<HTMLElement>('[aria-current="location"]');
      if (nav && selected && window.matchMedia('(max-width:600px)').matches) nav.scrollLeft = selected.offsetLeft - (nav.clientWidth - selected.clientWidth) / 2;
    };
    revealSelected();
    window.addEventListener('resize', revealSelected);
    return () => window.removeEventListener('resize', revealSelected);
  }, [status]);

  useEffect(() => {
    if (!VIEWS.some((view) => view.hash === hash) && hash !== '#next-specials') return;
    // A filtered section may only mount after the hash selects its view.
    const frame = requestAnimationFrame(() => document.getElementById(hash.slice(1))?.scrollIntoView({ block: 'start' }));
    return () => cancelAnimationFrame(frame);
  }, [hash]);

  return (
    <main className={styles.guide} data-landing lang="en">
      <LandingMark />
      <div className={styles.container}>
        <div className={styles.guideNav}>
          <Link href="/restaurants" className={styles.wordmark}><span aria-hidden="true">✳</span> The opening guide</Link>
          <nav ref={countryNav} className={styles.countryNav} aria-label="Restaurant guide country">
            {countries.map((country) => {
              const firstCity = availableRegions.find((city) => city.country === country)!;
              return <Link key={country} href={`/restaurants/${country === selectedCountry ? region.slug : firstCity.slug}`} aria-current={country === selectedCountry ? 'location' : undefined}>{country}</Link>;
            })}
          </nav>
        </div>

        {states.length > 1 && <nav ref={stateNav} className={styles.stateNav} aria-label={`${selectedCountry} restaurant guide states`}>
          {states.map((state) => {
            const firstCity = countryRegions.find((city) => city.state === state)!;
            return <Link key={state} href={`/restaurants/${state === selectedState ? region.slug : firstCity.slug}`} aria-current={state === selectedState ? 'location' : undefined}>{state}</Link>;
          })}
        </nav>}

        <nav ref={cityNav} className={styles.cityNav} aria-label={`${selectedState}, ${selectedCountry} restaurant guide cities`}>
          {cities.map((city) => <CityGuideLink key={city.slug} slug={city.slug} name={city.name} current={city.slug === region.slug} />)}
        </nav>

        <header className={styles.hero}>
          <div className={styles.heroCopy}>
            <p className={styles.eyebrow}>{establishedOnly ? 'GOOD FOOD. GREAT TABLES.' : 'GOOD FOOD. NEW BEGINNINGS.'}</p>
            <h1>{region.name}’s<br />next great <em>table.</em></h1>
            <p className={styles.lead}>{establishedOnly ? `Discover restaurants around ${region.name}, with menus, neighbourhoods, and local details to help you choose your next meal.` : 'The places about to open. The ones that just did. Your guide to what’s new on the local dining scene.'}</p>
          </div>
          {featured ? (
            <RestaurantPhotoGallery name={featured.name} href={href(featured)} photos={[{ src: featured.image!, alt: `${featured.name} · ${featured.imageNote ?? 'restaurant photo'}`, credit: featured.imageNote ?? '' }, ...summary.featuredPhotos ?? []]} className={`${styles.featured} ${styles.landingHero}`}>
              <div className={styles.featuredShade} />
              <span className={styles.featuredBadge}>{openingGroup(featured, today) === 'new' ? 'RECENTLY OPENED' : 'ON THE HORIZON'}</span>
              <div className={styles.featuredCopy}><p>{featured.neighborhood} · {featured.cuisine}{featured.kidsFriendly ? ' · Kids friendly' : ''}</p><h2>{featured.name}</h2><span>Discover the opening <span aria-hidden="true">↗</span></span></div>
              {featured.imageNote && <span className={styles.featuredNote}>{featured.imageNote}</span>}
            </RestaurantPhotoGallery>
          ) : featuredTop ? (
            <RestaurantPhotoGallery name={featuredTop.name} href={pinPath({ id: featuredTop.pinId, title: featuredTop.pinTitle })} photos={[{ src: featuredTop.image!, alt: featuredTop.name, credit: featuredTop.imageCredit }, ...summary.featuredPhotos ?? []]} className={`${styles.featured} ${styles.landingHero}`}>
              <div className={styles.featuredShade} />
              <span className={styles.featuredBadge}>CHRONOPIN SELECTION</span>
              <div className={styles.featuredCopy}><p>{featuredTop.neighborhood} · {featuredTop.cuisine}{featuredTop.kidsFriendly ? ' · Kids friendly' : ''}</p><h2>{featuredTop.name}</h2><span>Explore the restaurant <span aria-hidden="true">↗</span></span></div>
              <span className={styles.featuredNote}>{featuredTop.imageCredit}</span>
            </RestaurantPhotoGallery>
          ) : <div className={styles.noFeature}><span aria-hidden="true">✳</span><p>A new chapter<br />for local dining.</p></div>}
        </header>

        <section id="openings" className={styles.openings} aria-label="Browse restaurants">
          <div className={styles.browseHeading}><div><p className={styles.eyebrow}>THE LOCAL LINEUP</p><h2>{truck ? 'Good food, on wheels.' : court ? 'Many kitchens, one table.' : iconic ? 'The dishes this city is known for.' : top ? 'Great tables, already here.' : 'Something new on the menu.'}</h2></div><div className={styles.searchWrap}><label className={styles.searchField}><Icon name="search" className={styles.searchIcon} /><span className="sr-only">Search restaurants</span><input type="search" value={search} onChange={(event) => setSearch(event.target.value)} placeholder={`Search ${region.name} restaurants`} aria-label="Search restaurants" maxLength={80} /></label><span>{region.name} edition</span></div></div>
          <div className={styles.filters}>
            <nav ref={viewNav} className={styles.statusFilters} aria-label="Restaurant view">
              {views.map((item) => <Anchor key={item.key} href={queryTabHref(pathname, 'view', item.key)} aria-label={`${item.label} ${counts[item.key]}`} aria-current={status === item.key ? 'location' : undefined} onClick={selectQueryTab('view', item.key, () => { if ((item.key === 'top' || item.key === 'iconic' || item.key === 'trucks' || item.key === 'courts') !== top || (item.key === 'discounts') !== discounts) setNeighborhood('all'); })}><span className={styles.viewLabel} aria-hidden="true">{item.label}</span><span className={styles.mobileViewLabel} aria-hidden="true">{item.mobileLabel}</span><span className={styles.viewCount} aria-hidden="true"><span>·</span>{counts[item.key].toString().padStart(2, '0')}</span></Anchor>)}
            </nav>
            <div className={styles.filterFields}>
              <label className={styles.neighborhoodField}><span className="sr-only">Neighborhood</span><select aria-label="Neighborhood" value={neighborhood} onMouseDown={(event) => { event.currentTarget.dataset.mouse = ''; }} onKeyDown={(event) => { delete event.currentTarget.dataset.mouse; }} onBlur={(event) => { delete event.currentTarget.dataset.mouse; }} onChange={(event) => setNeighborhood(event.target.value)}><option value="all">All neighborhoods</option>{neighborhoods.map((name) => <option key={name} value={name}>{name}</option>)}</select><Icon name="chevron" className={styles.selectChevron} /></label>
            </div>
          </div>
          {discounts ? <AvailableRestaurantOffers key={region.slug} regionSlug={region.slug} neighborhood={neighborhood} q={searchTerm} initialPages={initialPages as Record<string, GuidePage<ScheduledRestaurantOffer>>} timeZone={timeZone} city={region.name} guide={region} /> : <>
          {pages.ready && <p className={styles.results} aria-live="polite">{shown} {truck ? (shown === 1 ? 'food truck' : 'food trucks') : court ? (shown === 1 ? 'food court' : 'food courts') : iconic ? (shown === 1 ? 'iconic dish' : 'iconic dishes') : top ? (shown === 1 ? 'restaurant' : 'restaurants') : (shown === 1 ? 'opening' : 'openings')} to explore{neighborhood !== 'all' ? ` in ${neighborhood}` : ''}{searchTerm ? ` matching “${searchTerm}”` : ''}</p>}
          {pages.ready && !shown ? <div className={styles.empty}><h3>{neighborhood !== 'all' || searchTerm ? (truck ? 'No food trucks match those filters.' : court ? 'No food courts match those filters.' : iconic ? 'No iconic dishes match those filters.' : top ? 'No top restaurants match those filters.' : 'No openings match those filters.') : truck ? 'No food trucks listed yet.' : court ? 'No food courts listed yet.' : iconic ? 'No iconic dishes listed yet.' : top ? 'No top restaurant selections yet.' : status === 'new' ? 'No confirmed openings in the last 90 days yet.' : 'No upcoming openings announced yet.'}</h3><p>{searchTerm ? 'Try another search.' : neighborhood !== 'all' ? 'Try another neighborhood.' : 'Check back for newly sourced restaurants in this region.'}</p>{(neighborhood !== 'all' || searchTerm) && <button type="button" onClick={reset}>Clear filters ↗</button>}</div> : court ? <FoodCourtSection pages={pages as GuidePages<TopRestaurant>} pathname={pathname} mapHref={`/map?${selectedMapParams}`} /> : top ? <TopRestaurantSection truck={truck} iconic={iconic} pageHref={(page) => guidePageHref(pathname, status, page, truck ? '#food-trucks' : iconic ? '#iconic-dishes' : '#top-restaurants')} pages={pages as GuidePages<TopRestaurant>} sortState={selectedSort} mapHref={`/map?${selectedMapParams}`} /> : status === 'upcoming'
            ? <OpeningSection pageHref={(page) => guidePageHref(pathname, 'upcoming', page, '#upcoming')} id="upcoming" title="On the horizon" subtitle="Announced openings worth keeping an eye on." pages={pages as GuidePages<Restaurant>} group="upcoming" today={today} href={href} sortState={upcomingSort} mapHref={`/map?${selectedMapParams}`} />
            : <OpeningSection pageHref={(page) => guidePageHref(pathname, 'new', page, '#new')} id="new" title="Freshly opened" subtitle="New tables, new flavors. Opened within the last 90 days." pages={pages as GuidePages<Restaurant>} group="new" today={today} href={href} sortState={recentSort} mapHref={`/map?${selectedMapParams}`} />}
          </>}
        </section>

        <aside className={styles.editorialNote}><span aria-hidden="true">✳</span><div><h2>A date is a starting point.</h2><p>Opening plans can change. Month and season dates are estimates, and a passed estimate never means a restaurant is confirmed open. Each pin links to the reporting behind it—check the latest details before making plans.</p>{previewSnapshot && <p className={styles.previewNote}>Local preview: published {region.name} pins from October 6, 2026.</p>}</div><Anchor href={views.find((view) => view.key === status)?.hash ?? '#openings'} onClick={() => setNeighborhood('all')}>Back to restaurants ↗</Anchor></aside>
      </div>
    </main>
  );
}

type SortState = ReturnType<typeof useRestaurantSort>;
function RestaurantSortFeedback({ state }: { state: SortState }) {
  return <div className={styles.restaurantSortNotes}><RestaurantSortNote state={state} />{(state.sort === 'food-price' || state.sort === 'drink-price') && <p className={styles.offerSortNote}>{state.reverse ? 'Highest' : 'Lowest'} typical {state.sort === 'food-price' ? 'food' : 'drink'} price first (median of published menu prices). Restaurants without published prices retain their guide order and appear last.</p>}{state.sort === 'rating' && <p className={styles.offerSortNote}>{state.reverse ? 'Lowest' : 'Highest'} published rating first. Restaurants without ratings retain their guide order and appear last.</p>}</div>;
}
function RestaurantFacts({ details, sortState }: { details?: RestaurantDetails; sortState?: SortState }) {
  const rating = details?.rating;
  const origin = sortState?.origin;
  const distance = restaurantDistance(details, origin);
  return <>
    {rating && <p className={styles.offerReview}>{rating.url ? <Anchor href={rating.url} target="_blank" rel="noopener noreferrer">★ {rating.score}/{rating.scoreMax} · {rating.source} ↗</Anchor> : <>★ {rating.score}/{rating.scoreMax} · {rating.source}</>}</p>}
    {distance !== undefined
      ? <p className={styles.offerDistance} title="Approximate straight-line distance">{formatDistance(distance, usesImperial())} {origin && origin.source !== 'device' && origin.name ? `from ${origin.name}` : 'away'}</p>
      : sortState?.sort === 'distance' ? <p className={styles.offerDistance}>Distance unavailable</p> : null}
  </>;
}

function TopRestaurantSection({ truck, iconic, pages, pageHref, sortState, mapHref }: { truck?: boolean; iconic?: boolean; pages: GuidePages<TopRestaurant>; pageHref: (page: number) => string; sortState?: SortState; mapHref?: string }) {
  const restaurants = pages.items;
  const details = pages.details;
  const sectionId = truck ? 'food-trucks' : iconic ? 'iconic-dishes' : 'top-restaurants';
  return <section id={sectionId} className={styles.section} aria-labelledby={`${sectionId}-title`}>
    <div className={`${styles.sectionHeading} ${sortState ? styles.sortedSectionHeading : ''}`}><div><h2 id={`${sectionId}-title`}>{truck ? 'Food trucks' : iconic ? 'Iconic dishes' : 'Top restaurants'} <span>{pages.total.toString().padStart(2, '0')}</span></h2><p>{truck ? 'Mobile kitchens worth tracking down.' : iconic ? 'The restaurants behind the city’s most famous local foods.' : 'Established favorites for your next meal.'}</p></div>{sortState && mapHref ? <RestaurantControls state={sortState} label={truck ? 'food trucks' : iconic ? 'iconic dishes' : 'top restaurants'} mapHref={mapHref} /> : <span className={styles.sectionSymbol} aria-hidden="true">✳</span>}</div>
    {sortState && <RestaurantSortFeedback state={sortState} />}
    {restaurants.length > 0 && <p className={styles.topNote}>{iconic ? 'Each card names the local dish the restaurant is best known for; the description says where the dish comes from and why it counts. This is a Chronopin editorial selection, not an external award.' : truck ? 'Food trucks move and keep their own schedules. Each card shows the truck’s usual base or most recent verified stop; check the truck’s own page for today’s location and hours.' : restaurants.every((restaurant) => restaurant.recognition.startsWith('MICHELIN')) ? 'A curated selection from the MICHELIN Guide, covering starred dining, Bib Gourmand value picks, and selected restaurants. Each card links to its recognition. Dollar signs are the guide’s price ranges.' : 'A Chronopin editorial selection of established restaurants. Each card links to the restaurant’s information; this selection is not an external award.'} Checked {new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${restaurants[0].checkedAt}T00:00:00Z`))}.</p>}
    <PagedCardGrid pages={pages} pageHref={pageHref}>{(restaurant) => {
      const isKidsFriendly = Boolean(restaurant.kidsFriendly || details[restaurant.pinId]?.kidsFriendly);
      return (
      <article key={restaurant.slug} className={styles.card}>
        <CardLike pin={{ id: restaurant.pinId }} />
        <RestaurantPhotoGallery name={restaurant.name} href={pinPath({ id: restaurant.pinId, title: restaurant.pinTitle })} photos={[
          restaurant.image ? { src: restaurant.image, alt: restaurant.name, credit: restaurant.imageCredit } : undefined,
          ...details[restaurant.pinId]?.photos ?? [],
        ]} badge={<span className={`${styles.cardBadge} ${styles.openBadge}`}>{iconic ? 'ICONIC' : restaurant.recognition}</span>} />
        <div className={styles.cardBody}>
          <p className={styles.cardMeta}>{restaurant.neighborhood}<span aria-hidden="true">·</span>{restaurant.cuisine}{restaurant.priceRange && <><span aria-hidden="true">·</span><span aria-label={`Guide price range ${restaurant.priceRange.length} of 4`}>{restaurant.priceRange}</span></>}{isKidsFriendly && <><span aria-hidden="true">·</span><span className={styles.kidsBadge}>Kids friendly</span></>}</p>
          <h3><Link href={pinPath({ id: restaurant.pinId, title: restaurant.pinTitle })}>{restaurant.name}</Link></h3>
          {iconic && restaurant.iconicDish && <p className={styles.iconicDish}><span>Known for</span> {restaurant.iconicDish}</p>}
          <RestaurantFacts details={details[restaurant.pinId]} sortState={sortState} />
          <p className={styles.cardDescription}>{restaurant.description}</p>
          <RestaurantCardMenus pinId={restaurant.pinId} menus={details[restaurant.pinId]?.menus} restaurant={restaurant.name} preferDrinks={sortState?.sort === 'drink-price'} />
          <p className={styles.topAddress}>{restaurant.address}</p>
          <div className={styles.topLinks}><Link href={pinPath({ id: restaurant.pinId, title: restaurant.pinTitle })}>View restaurant ↗</Link><Anchor href={restaurant.websiteUrl} target="_blank" rel="noopener noreferrer">Visit website ↗</Anchor></div>
        </div>
      </article>
    );}}</PagedCardGrid>
  </section>;
}

function OpeningSection({ pageHref, id, title, subtitle, pages, group, today, href, sortState, mapHref }: { pageHref: (page: number) => string; id: string; title: string; subtitle: string; pages: GuidePages<Restaurant>; group: OpeningGroup; today: string; href: (restaurant: Restaurant) => string; sortState?: SortState; mapHref?: string }) {
  const details = pages.details;
  return <section id={id} className={styles.section} aria-labelledby={`${id}-title`}>
    <div className={`${styles.sectionHeading} ${sortState ? styles.sortedSectionHeading : ''}`}><div><h2 id={`${id}-title`}>{title} <span>{pages.total.toString().padStart(2, '0')}</span></h2><p>{subtitle}</p></div>{sortState && mapHref ? <RestaurantControls state={sortState} label={group === 'upcoming' ? 'coming soon restaurants' : 'just opened restaurants'} mapHref={mapHref} openingDate={group === 'upcoming'} /> : <span className={styles.sectionSymbol} aria-hidden="true">{group === 'new' ? '↗' : '✳'}</span>}</div>
    {sortState && <RestaurantSortFeedback state={sortState} />}
    <PagedCardGrid pages={pages} pageHref={pageHref}>{(restaurant) => {
      const isKidsFriendly = Boolean(restaurant.kidsFriendly || details[restaurant.id]?.kidsFriendly);
      return (
      <article key={restaurant.id} className={styles.card}>
        <CardLike pin={{ id: restaurant.id }} />
        <RestaurantPhotoGallery name={restaurant.name} href={href(restaurant)} photos={[
          restaurant.image ? { src: restaurant.image, alt: `${restaurant.name} · ${restaurant.imageNote ?? 'restaurant photo'}`, credit: restaurant.imageNote ?? '' } : undefined,
          ...details[restaurant.id]?.photos ?? [],
        ]} badge={<span className={`${styles.cardBadge} ${group === 'new' ? styles.openBadge : ''}`}>{group === 'new' ? 'JUST OPENED' : restaurant.day <= today ? 'AWAITING UPDATE' : 'COMING SOON'}</span>} />
        <div className={styles.cardBody}>
          <p className={styles.cardMeta}>{restaurant.neighborhood}<span aria-hidden="true">·</span>{restaurant.cuisine}{restaurant.priceRange && <><span aria-hidden="true">·</span><span aria-label={`Restaurant price range ${restaurant.priceRange.length} of 4`}>{restaurant.priceRange}</span></>}{isKidsFriendly && <><span aria-hidden="true">·</span><span className={styles.kidsBadge}>Kids friendly</span></>}</p>
          <h3><Link href={href(restaurant)}>{restaurant.name}</Link></h3>
          <RestaurantFacts details={details[restaurant.id]} sortState={sortState} />
          <p className={styles.cardDescription}>{restaurant.description}</p>
          <RestaurantCardMenus pinId={restaurant.id} menus={details[restaurant.id]?.menus} restaurant={restaurant.name} preferDrinks={sortState?.sort === 'drink-price'} />
          <div className={styles.cardFoot}><div><span>{group === 'new' ? 'OPENED' : restaurant.day <= today ? 'LAST ANNOUNCED TARGET' : 'EXPECTED OPENING'}</span><strong><time dateTime={restaurant.day}>{restaurant.dateLabel}</time>{restaurant.estimated && <small>Estimated</small>}</strong></div><Link href={href(restaurant)} aria-label={`Read about ${restaurant.name}`} className={styles.cardArrow}>↗</Link></div>
        </div>
      </article>
    );}}</PagedCardGrid>
  </section>;
}
