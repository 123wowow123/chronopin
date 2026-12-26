import { describe, expect, it } from 'vitest';
import { RESTAURANT_REGIONS, type Restaurant } from '@/lib/restaurants';
import { distanceKm } from '@/lib/distance';
import { activeRestaurantOffer, restaurantOfferSections, restaurantOfferVenueKey, restaurantOffersToShow, scheduleRestaurantOffers } from '@/lib/restaurantOffers';
import { buildRestaurantOffers, regionalRestaurantOffers as loadOffers } from './restaurantOffers';
import specialCatalog from '@/server/data/restaurantSpecials.json';
import menuCatalog from '@/server/data/restaurantMenus.json';
import type { RestaurantSpecialVenue } from '@/server/model/restaurantSpecialVenue';

const records = [
  ...specialCatalog.map(({ regionSlug, ...profile }) => ({ regionSlug, profile })),
  ...menuCatalog.filter((profile) => profile.specials.length).map((profile) => ({ regionSlug: null, profile })),
].map((record, index) => ({ ...record, id: index + 1, enabled: true, revision: 1, utcUpdatedDateTime: new Date() })) as RestaurantSpecialVenue[];
function regionalRestaurantOffers(...args: Parameters<typeof loadOffers>) { return buildRestaurantOffers(args[0], args[1], args[2], args[3], records); }

const venue: Restaurant = {
  id: 1, title: 'Maranello opening', name: 'Maranello', sourceUrl: 'https://www.maranellosd.com/', description: '',
  confirmed: true, day: '2026-01-01', estimated: false, dateLabel: 'Jan 1', neighborhood: 'San Diego', cuisine: 'Italian',
  image: null, imageNote: null, address: 'Test address',
};

// Fort Lauderdale's only researched venue (Daniel's) has no OpenTable rating yet, and Honolulu's (Hy's)
// publishes prices without a stated discount, and so does Palm Springs' (The Tropicale), so none qualify as discounts yet.
// Tucson, Joshua Tree, and Flagstaff content was added through the admin API only, so they have no seeded offers.
const NO_SPECIALS_YET = ['fort-lauderdale', 'honolulu', 'palm-springs', 'joshua-tree', 'flagstaff', 'edmonds-wa', 'rancho-santa-fe', 'comfort-tx', 'abita-springs', 'west-jefferson-nc', 'lovettsville-va', 'leonardtown', 'koloa-hi', 'homer-ak', 'coupeville', 'dunsmuir', 'enterprise-or', 'dorset-vt', 'waitsfield-vt', 'rockport-me', 'blue-hill-me', 'talkeetna', 'petoskey', 'cooperstown', 'meredith-nh', 'ogunquit', 'wallace-id', 'ely-mn', 'cashiers-nc', 'palmetto-bluff', 'kiawah-island', 'new-paltz', 'skytop-pa', 'ponte-vedra-beach', 'dayton-or', 'bow-wa', 'walland-tn', 'lewiston-id', 'brenham-tx', 'hailey-id', 'kanab', 'manitou-springs', 'berkeley-springs', 'winona-mn', 'fish-creek-wi', 'sister-bay', 'harbor-springs', 'put-in-bay', 'oberlin', 'stonington', 'millbrook-ny', 'littleton-nh', 'harrisonburg', 'litchfield', 'lawrence-ks', 'sewanee', 'midway-ky', 'berea-ky', 'sisters-or', 'jerome-az', 'torrey-ut', 'sheridan-wy', 'dahlonega', 'lynden', 'sonora-ca', 'farmville-va', 'wilson-nc', 'ocracoke', 'quakertown', 'tucson', 'portland', 'denver', 'new-orleans', 'cancun', 'charleston', 'santa-fe', 'savannah', 'salt-lake-city', 'minneapolis', 'napa', 'santa-barbara', 'sedona', 'asheville', 'maui', 'key-west', 'san-juan', 'monterey', 'park-city', 'aspen', 'portland-me', 'kauai', 'sonoma', 'bozeman', 'jackson-hole', 'kansas-city', 'memphis', 'newport', 'anchorage', 'carmel', 'bend', 'st-augustine', 'scottsdale', 'telluride', 'burlington', 'bar-harbor', 'kona', 'lake-tahoe', 'vail', 'breckenridge', 'st-petersburg', 'sarasota', 'marthas-vineyard', 'nantucket', 'st-louis', 'madison', 'milwaukee', 'destin', 'louisville', 'cincinnati', 'detroit', 'naples-fl', 'palm-beach', 'pittsburgh', 'annapolis', 'providence', 'albuquerque', 'oklahoma-city', 'omaha', 'birmingham', 'indianapolis', 'greenville', 'cleveland', 'durham', 'buffalo', 'raleigh', 'richmond', 'baltimore', 'mendocino', 'san-luis-obispo', 'sun-valley', 'missoula', 'rapid-city', 'galveston', 'biloxi', 'hilton-head', 'cape-cod', 'el-paso', 'bentonville', 'chattanooga', 'lexington', 'knoxville', 'charlottesville', 'wilmington', 'hudson', 'saratoga-springs', 'stowe', 'kennebunkport', 'reno', 'boise', 'sioux-falls', 'des-moines', 'clearwater', 'tampa', 'myrtle-beach', 'virginia-beach', 'bellingham', 'tacoma', 'corpus-christi', 'wichita', 'fargo', 'pensacola', 'rochester-ny', 'ithaca', 'fayetteville', 'baton-rouge', 'mobile', 'ann-arbor', 'lancaster-pa', 'outer-banks', 'big-sur', 'hood-river', 'paso-robles', 'walla-walla', 'door-county', 'amelia-island', 'st-simons-island', 'portsmouth-nh', 'camden-me', 'san-juan-islands', 'half-moon-bay', 'leavenworth', 'ojai', 'laguna-beach', 'whitefish', 'durango', 'taos', 'marfa', 'traverse-city', 'cape-may', 'mystic', 'santa-cruz', 'malibu', 'newport-beach', 'saugatuck', 'berkshires', 'new-haven', 'woodstock-vt', 'block-island', 'olympia', 'palm-desert', 'boulder', 'fort-collins', 'colorado-springs', 'lubbock', 'waco', 'bloomington-in', 'athens-ga', 'columbia-sc', 'roanoke', 'chapel-hill', 'fredericksburg-va', 'albany', 'hanover', 'encinitas', 'prescott', 'champaign', 'macon', 'winston-salem', 'greensboro', 'ashland-or', 'santa-monica', 'long-beach', 'pasadena', 'spokane', 'syracuse', 'princeton', 'asbury-park', 'salem-ma', 'provincetown', 'ventura', 'montclair', 'jersey-city', 'hartford', 'corvallis', 'st-helena', 'riverside', 'stillwater-mn', 'state-college', 'harrisburg', 'bethlehem-pa', 'rhinebeck', 'brattleboro', 'rockland-me', 'calistoga', 'mill-valley', 'cambria', 'los-olivos', 'dripping-springs', 'hot-springs-ar', 'tybee-island', 'beaufort-sc', 'jupiter-fl', 'alexandria-va', 'rehoboth-beach', 'pismo-beach', 'ouray', 'crested-butte', 'steamboat-springs', 'lafayette-la', 'lake-geneva', 'mackinac-island', 'yellow-springs', 'skaneateles', 'montpelier', 'east-hampton', 'watch-hill', 'boothbay-harbor', 'bodega-bay', 'seaside-fl', 'apalachicola', 'staunton-va', 'chelan', 'mount-dora', 'gettysburg', 'kennett-square', 'west-chester-pa', 'beacon-ny', 'st-thomas', 'st-john', 'st-croix', 'oakland', 'saratoga-ca', 'los-gatos', 'aptos', 'los-alamos', 'dana-point', 'la-jolla', 'del-mar', 'healdsburg', 'san-rafael', 'berkeley', 'menlo-park', 'san-mateo', 'redwood-city', 'manhattan-beach', 'west-hollywood', 'costa-mesa', 'yachats', 'newberg', 'anacortes', 'gig-harbor', 'kirkland', 'culver-city', 'beverly-hills', 'franklin-tn', 'pigeon-forge', 'gatlinburg', 'geneva-ny', 'allentown', 'westport-ct', 'brookline-ma', 'cambridge-ma', 'newburyport', 'st-george-ut', 'springdale', 'tubac', 'grand-junction', 'buena-vista-co', 'golden-co', 'jekyll-island', 'sea-island', 'williamsburg', 'beaufort-nc', 'grapevine', 'round-top', 'dubuque', 'marquette', 'south-haven', 'holland-mi', 'red-bank', 'saugerties', 'tarrytown', 'anna-maria-island', 'venice-fl', 'captiva', 'islamorada', 'coconut-grove', 'surfside-fl', 'pacifica', 'tiburon', 'yountville', 'burlingame', 'pacific-grove', 'nevada-city', 'solvang', 'santa-ynez', 'san-juan-capistrano', 'oceanside', 'solana-beach', 'chatham-ma', 'chico', 'redondo-beach', 'sanibel', 'frederick-md', 'north-conway', 'bainbridge-island', 'big-bear-lake', 'julian-ca', 'fairhope', 'sebastopol', 'san-anselmo', 'larkspur', 'los-altos', 'trinidad-ca', 'tahoe-city', 'rancho-mirage', 'la-quinta', 'highlands-nc', 'blowing-rock', 'great-barrington', 'bennington-vt', 'old-saybrook', 'hanover-nh', 'kittery', 'falmouth-ma', 'fairfield-ct', 'west-hartford', 'guilford-ct', 'bridgehampton', 'bayfield-wi', 'arroyo-grande', 'sausalito', 'capitola', 'murphys-ca', 'mammoth-lakes', 'chagrin-falls', 'concord-nh', 'damariscotta', 'mcminnville', 'laramie', 'custer-sd', 'gruene', 'decorah', 'hermann-mo', 'leesburg-va', 'smithfield-va', 'elk-ca', 'occidental-ca', 'moss-landing', 'grass-valley', 'corona-del-mar', 'lockhart-tx', 'taylor-tx', 'ocean-city-nj', 'glen-ellen', 'danville-ca', 'winters-ca', 'livermore', 'oakhurst-ca', 'placerville', 'south-lake-tahoe', 'carlsbad', 'idyllwild', 'atascadero', 'washington-va', 'warrenton-va', 'irvington-va', 'fenwick-island', 'summit-nj', 'ridgewood-nj', 'vicksburg', 'clarksdale', 'gulf-shores', 'frankfort-mi', 'suttons-bay', 'bardstown', 'granville-oh', 'bluffton-sc', 'pawleys-island', 'folly-beach', 'sullivans-island', 'murrells-inlet', 'duck-nc', 'kitty-hawk', 'fort-walton-beach', 'st-pete-beach', 'crystal-river', 'daytona-beach', 'guerneville', 'coronado', 'fernandina-beach', 'delray-beach', 'greenwich-ct', 'new-canaan', 'narragansett', 'marblehead', 'cold-spring-ny', 'lake-george', 'san-clemente', 'ketchum', 'cocoa-beach', 'coral-gables', 'orange-beach', 'longboat-key', 'marco-island', 'mount-pleasant-sc', 'chadds-ford', 'bethany-beach', 'shelter-island', 'montauk', 'south-kingstown', 'cohasset', 'plymouth-ma', 'vineyard-haven', 'oak-bluffs', 'edgartown', 'haleiwa', 'wailea', 'waimea-hi', 'sitka', 'dunedin-fl', 'stuart-fl', 'port-aransas', 'alys-beach', 'rosemary-beach', 'middleburg-va', 'gilbert-az', 'lincoln-ne', 'college-station', 'little-rock', 'galena-il', 'jackson-ms', 'huntsville', 'montgomery', 'ocala', 'lakeland', 'morgantown', 'larchmont', 'redding', 'sunnyvale', 'campbell-ca', 'santa-maria', 'yakima', 'wenatchee', 'calabasas', 'kalispell', 'ogden', 'norman-ok', 'cedar-rapids', 'peoria', 'akron', 'st-charles-il', 'lake-forest-il', 'oak-park-il', 'evanston', 'roswell-ga', 'reston', 'falls-church', 'norfolk', 'wayne-pa', 'ardmore-pa', 'haddonfield', 'chevy-chase', 'silver-spring', 'columbia-md', 'phoenixville', 'collingswood', 'bernardsville', 'bronxville', 'garden-city-ny', 'stamford', 'huntington-ny', 'swampscott', 'woodinville', 'redmond-wa', 'folsom', 'frisco-co', 'silverthorne', 'branson', 'georgetown-tx', 'mckinney', 'northville', 'hendersonville-nc', 'cleveland-heights', 'sanford-fl', 'davidson-nc', 'cary-nc', 'glen-ellyn', 'hinsdale', 'la-grange-il', 'glencoe-il', 'homewood-al', 'novato', 'woodside-ca', 'portola-valley', 'fullerton', 'scituate', 'port-angeles', 'dundee-or', 'oro-valley', 'cody-wy', 'montrose-co', 'ruidoso', 'morrison-co', 'orcutt', 'encino', 'alhambra', 'smyrna-ga', 'canton-ga', 'dunwoody', 'thomasville-ga', 'valdosta', 'estero', 'winter-haven', 'titusville-fl', 'key-biscayne', 'aventura', 'hollywood-fl', 'pompano-beach', 'deerfield-beach', 'boynton-beach', 'havre-de-grace', 'occoquan', 'rockville', 'suffolk-va', 'yorktown-va', 'edgewater-nj', 'nashua', 'lowell-ma', 'milton-ga', 'pinehurst', 'southern-pines', 'alpine-tx', 'banner-elk', 'camden-sc', 'big-sky', 'shepherdstown', 'chincoteague', 'phoenicia', 'port-washington', 'riverhead', 'northampton', 'gloucester', 'walnut-creek', 'amarillo', 'ames', 'wayzata', 'tuscaloosa', 'sewickley', 'hershey', 'easton-pa', 'san-marcos-tx', 'cedar-park', 'southlake', 'covington-ky', 'johnson-city', 'bismarck', 'la-crosse', 'baileys-harbor', 'gainesville-fl', 'fremont-ca', 'roseville-ca', 'vestavia-hills', 'southampton', 'water-mill', 'sandwich-ma', 'wellfleet', 'tabernash', 'idaho-springs', 'nederland-co', 'monroe-la', 'reading-pa', 'newburgh', 'conway-ar', 'wauwatosa', 'spanish-fort', 'plant-city', 'new-smyrna-beach', 'matthews-nc', 'pittsboro', 'new-albany-in', 'north-ridgeville', 'ketchikan', 'bandon', 'depoe-bay', 'buffalo-gap', 'granbury', 'towson', 'newport-news', 'atlantic-city', 'new-brunswick', 'moscow-id', 'wichita-falls', 'olathe', 'joliet', 'carlisle-pa', 'bay-shore', 'rutland-vt', 'killington', 'middletown-ct', 'somerville-ma', 'augusta-me'];

describe('regional restaurant offers', () => {
  it('shows Puesto Mission Valley once with Happy hour and Taco Tuesday tabs', () => {
    const puesto = records.find((record) => record.profile.name === 'Puesto Mission Valley')!;
    // Taco Tuesday was added through the runtime API after the bundled snapshot.
    const profile = { ...puesto.profile, specials: [...puesto.profile.specials, {
      kind: 'other' as const, title: 'Taco Tuesday', description: 'Half off all tacos every Tuesday from 3 pm to close.',
      sourceUrl: 'https://www.eatpuesto.com/san-diego/', discounted: true,
      availability: { windows: [{ days: [2], start: '15:00', end: '21:00' }] },
    }] };
    const offers = buildRestaurantOffers([], [], '2026-10-13', 'san-diego', [{ ...puesto, profile }]);
    const sections = restaurantOfferSections(offers, new Date('2026-10-13T23:00:00Z'), 'America/Los_Angeles');
    const cards = [...sections.available, ...sections.upcoming].filter((card) => card.name === 'Puesto Mission Valley');
    expect(cards).toHaveLength(1);
    expect(cards[0].offers?.map((item) => [item.special.title, item.end])).toEqual([['Happy hour', '17:00'], ['Taco Tuesday', '21:00']]);
  });

  it('groups every city’s duplicate specials before pagination without losing eligible offers', () => {
    for (const region of RESTAURANT_REGIONS) {
      const offers = regionalRestaurantOffers([], [], '2026-10-13', region.slug);
      const now = new Date('2026-10-13T23:00:00Z');
      const schedule = scheduleRestaurantOffers(offers, now, region.timeZone);
      const sections = restaurantOfferSections(offers, now, region.timeZone);
      const cards = [...sections.available, ...sections.upcoming];
      expect(new Set(cards.map(restaurantOfferVenueKey)).size, region.slug).toBe(cards.length);
      for (const card of cards) {
        const expected = [...schedule.available, ...schedule.upcoming].filter((offer) => restaurantOfferVenueKey(offer) === restaurantOfferVenueKey(card));
        expect(card.offers?.map((item) => item.id).sort(), `${region.slug}: ${card.name}`).toEqual([...new Set(expected.map((item) => item.id))].sort());
      }
    }
  });

  it('includes a dated seasonal menu without inventing a discount', () => {
    const special = { kind: 'other' as const, title: 'Seasonal menu', description: 'Published seasonal menu', sourceUrl: 'https://example.com/seasonal', discounted: false, limitedTime: true, validFrom: '2026-10-16', validThrough: '2026-11-28', availability: { windows: [{ days: [5, 6], start: '17:30', end: '21:00' }] } };
    const profile = { pinSourceUrl: special.sourceUrl, name: 'Seasonal venue', checkedAt: '2026-10-10', neighborhood: 'Test area', address: 'Test address', websiteUrl: special.sourceUrl, menus: [], specials: [special] };
    const record = { id: 9000, regionSlug: 'tianjin', profile, enabled: true, revision: 1, utcUpdatedDateTime: new Date() };
    const offers = buildRestaurantOffers([], [], '2026-10-10', 'tianjin', [record]);
    expect(offers).toHaveLength(1);
    expect(restaurantOffersToShow(offers, new Date('2026-10-10T00:00:00Z'), 'Asia/Shanghai').offers).toHaveLength(1);
    expect(restaurantOffersToShow(offers, new Date('2026-11-29T00:00:00Z'), 'Asia/Shanghai').offers).toEqual([]);
    expect(buildRestaurantOffers([], [], '2026-10-10', 'tianjin', [{ ...record, profile: { ...profile, specials: [{ ...special, validThrough: undefined }] } }])).toEqual([]);
  });

  it('excludes Taiwan public holidays and retains upcoming specials without ratings', () => {
    const taichung = regionalRestaurantOffers([], [], '2026-10-10', 'taichung')[0];
    expect(taichung.menu?.currency).toBe('TWD');
    expect(taichung.special.availability?.excludedDates).toContain('2026-10-10');
    expect(taichung.special.availability?.excludedDates).toContain('2026-10-09');
    expect(taichung.special.availability?.excludedDates).toContain('2026-12-25');
    expect(activeRestaurantOffer(taichung.special, new Date('2026-10-10T07:00:00Z'), 'Asia/Taipei')).toBeNull();
    expect(activeRestaurantOffer(taichung.special, new Date('2026-10-16T07:00:00Z'), 'Asia/Taipei')).not.toBeNull();
    expect(restaurantOffersToShow([taichung], new Date('2026-10-10T07:00:00Z'), 'Asia/Taipei').offers).toHaveLength(1);
    const taipei = regionalRestaurantOffers([], [], '2026-10-10', 'taipei')[0];
    expect(taipei.special.availability?.excludedDates).toContain('2026-09-28');
    expect(taipei.special.availability?.excludedDates).toContain('2026-10-26');
    expect(activeRestaurantOffer(taipei.special, new Date('2026-10-26T08:00:00Z'), 'Asia/Taipei')).toBeNull();
    const kaohsiung = regionalRestaurantOffers([], [], '2026-12-31', 'kaohsiung')[0];
    expect(activeRestaurantOffer(kaohsiung.special, new Date('2026-12-31T11:00:00Z'), 'Asia/Taipei')).not.toBeNull();
    expect(restaurantOffersToShow([kaohsiung], new Date('2027-01-01T11:00:00Z'), 'Asia/Taipei').offers).toEqual([]);
  });
  it('honors Mexican promotion expiry and New Zealand branch hours', () => {
    for (const slug of ['guadalajara', 'monterrey', 'mexico-city']) {
      const offers = regionalRestaurantOffers([], [], '2026-10-08', slug);
      expect(offers).toHaveLength(1);
      expect(offers[0].menu?.currency).toBe('MXN');
      expect(offers[0].menu?.items[0].price).toBe(31);
      expect(activeRestaurantOffer(offers[0].special, new Date('2026-10-08T19:00:00Z'), 'America/Mexico_City')).not.toBeNull();
      expect(activeRestaurantOffer(offers[0].special, new Date('2026-10-09T19:00:00Z'), 'America/Mexico_City')).toBeNull();
      expect(restaurantOffersToShow(offers, new Date('2027-01-07T19:00:00Z'), 'America/Mexico_City').offers).toEqual([]);
    }
    const somm = regionalRestaurantOffers([], [], '2026-10-09', 'auckland')[0];
    expect(somm.menu?.items.find((item) => item.name === 'Guest beer')?.price).toBe(8);
    expect(activeRestaurantOffer(somm.special, new Date('2026-10-09T03:30:00Z'), 'Pacific/Auckland')).not.toBeNull();
    expect(activeRestaurantOffer(somm.special, new Date('2026-10-12T03:30:00Z'), 'Pacific/Auckland')).toBeNull();
    const rambler = regionalRestaurantOffers([], [], '2026-10-09', 'christchurch')[0];
    expect(activeRestaurantOffer(rambler.special, new Date('2026-10-12T03:30:00Z'), 'Pacific/Auckland')).not.toBeNull();
    expect(activeRestaurantOffer(rambler.special, new Date('2026-10-12T05:00:00Z'), 'Pacific/Auckland')).toBeNull();
  });
  it('uses Japanese holiday calendars and the published end date for researched Japan offers', () => {
    const osaka = regionalRestaurantOffers([], [], '2026-10-09', 'osaka');
    expect(osaka).toHaveLength(1);
    const happyHour = osaka[0];
    expect(happyHour.special.availability?.excludedDates).toContain('2026-10-12');
    expect(happyHour.special.availability?.excludedDates).toContain('2026-11-03');
    expect(activeRestaurantOffer(happyHour.special, new Date('2026-10-09T08:30:00Z'), 'Asia/Tokyo')).not.toBeNull();
    expect(activeRestaurantOffer(happyHour.special, new Date('2026-10-12T08:30:00Z'), 'Asia/Tokyo')).toBeNull();
    const tokyo = regionalRestaurantOffers([], [], '2026-10-09', 'tokyo')[0];
    expect(tokyo.menu?.items.map((item) => item.price)).toEqual([6100, 7800, 10000]);
    expect(activeRestaurantOffer(tokyo.special, new Date('2026-11-30T08:30:00Z'), 'Asia/Tokyo')).not.toBeNull();
    expect(activeRestaurantOffer(tokyo.special, new Date('2026-12-01T08:30:00Z'), 'Asia/Tokyo')).toBeNull();
    expect(activeRestaurantOffer(tokyo.special, new Date('2026-11-02T08:30:00Z'), 'Asia/Tokyo')).toBeNull();
    const kyoto = regionalRestaurantOffers([], [], '2026-10-09', 'kyoto')[0];
    expect(kyoto.menu?.items).toHaveLength(60);
    expect(activeRestaurantOffer(kyoto.special, new Date('2026-10-09T08:30:00Z'), 'Asia/Tokyo')).not.toBeNull();
    expect(activeRestaurantOffer(kyoto.special, new Date('2026-10-09T10:00:00Z'), 'Asia/Tokyo')).toBeNull();
  });
  it('attaches only discounted specials with known schedules to confirmed venues', () => {
    const offers = regionalRestaurantOffers([venue, venue, { ...venue, id: 2, sourceUrl: 'https://example.com/' }], [], '2026-10-07');
    expect(offers).toHaveLength(1);
    expect(offers[0].restaurantHref).toContain('/pin/1/');
    expect(offers[0].menu?.items.find((item) => item.name === 'Truffle Fries')?.price).toBe(8);
    // The bundled offer has no published hours, even though it appears on the menu.
    expect(offers[0].menu?.items.some((item) => item.name === 'Charcuterie board & Aperol Spritz carafe')).toBe(false);
    expect(regionalRestaurantOffers([{ ...venue, confirmed: false }], [], '2026-10-07')).toEqual([]);
    expect(regionalRestaurantOffers([{ ...venue, day: '2026-10-08' }], [], '2026-10-07')).toEqual([]);
  });
  it('excludes California public holidays for the La Jolla Social Hour', () => {
    const offers = regionalRestaurantOffers([{ ...venue, sourceUrl: 'https://www.telefericbarcelona.com/lajolla' }], [], '2026-11-26');
    expect(offers).toHaveLength(1);
    expect(offers[0].special.availability?.excludedDates).toContain('2026-11-26');
    expect(activeRestaurantOffer(offers[0].special, new Date('2026-11-27T00:00:00Z'), 'America/Los_Angeles')).toBeNull();
    expect(activeRestaurantOffer(offers[0].special, new Date('2026-11-25T00:00:00Z'), 'America/Los_Angeles')).not.toBeNull();
  });
  it('includes researched specials even when a city has no recent opening pins', () => {
    const offers = regionalRestaurantOffers([], [], '2026-10-07', 'san-diego');
    expect(new Set(offers.map((offer) => offer.name)).size).toBe(51);
    expect(offers.every((offer) => offer.photo?.src.startsWith('https://chronopin.blob.core.windows.net/thumb/restaurant-images/') && offer.photo.alt && offer.photo.sourceUrl)).toBe(true);
    expect(offers.every((offer) => offer.review!.score >= 4.5 && offer.review!.count >= 100)).toBe(true);
    expect(regionalRestaurantOffers([], [], '2026-10-07', 'san-antonio').map((offer) => offer.name)).toEqual(['Ladino', 'Fleming’s San Antonio']);
    expect(regionalRestaurantOffers([], [], '2026-10-07', 'paris')).toEqual([]);
  });
  it('provides highly rated upcoming specials and Azure photos for every US guide', () => {
    const now = new Date('2026-10-08T13:00:00Z');
    const cities = RESTAURANT_REGIONS.filter((region) => region.country === 'United States' && !NO_SPECIALS_YET.includes(region.slug));
    expect(cities).toHaveLength(25);
    for (const city of cities) {
      const offers = regionalRestaurantOffers([], [], '2026-10-07', city.slug);
      const shown = restaurantOffersToShow(offers, now, city.timeZone);
      expect(shown.upcoming, city.slug).toBe(true);
      expect(shown.offers.length, city.slug).toBeGreaterThan(0);
      for (const offer of shown.offers) {
        expect(offer.review!.score).toBeGreaterThanOrEqual(4.5);
        expect(offer.review!.count).toBeGreaterThanOrEqual(100);
        // Address geocoding must not silently place a branch in another city.
        expect(distanceKm(city, offer.location!), offer.name).toBeLessThan(50);
        const photoUrl = new URL(offer.photo!.src);
        expect(photoUrl.origin).toBe('https://chronopin.blob.core.windows.net');
        expect(photoUrl.pathname).toMatch(/^\/thumb\/restaurant-images\/.+-[a-f0-9]{16}\.webp$/);
        expect(offer.startsAt! > now.toISOString()).toBe(true);
      }
    }
  });
  it('uses branch service hours and distinguishes weekend food from drinks', () => {
    const miami = regionalRestaurantOffers([], [], '2026-10-07', 'miami')[0];
    expect(activeRestaurantOffer(miami.special, new Date('2026-10-08T20:30:00Z'), 'America/New_York')).toBeNull();
    expect(activeRestaurantOffer(miami.special, new Date('2026-10-08T21:00:00Z'), 'America/New_York')).not.toBeNull();
    const orsay = regionalRestaurantOffers([], [], '2026-10-07', 'jacksonville')[0];
    expect(activeRestaurantOffer(orsay.special, new Date('2026-10-10T15:00:00Z'), 'America/New_York')).toBeNull();
    expect(activeRestaurantOffer(orsay.special, new Date('2026-10-10T20:00:00Z'), 'America/New_York')).not.toBeNull();
    const boston = regionalRestaurantOffers([], [], '2026-10-07', 'boston')[0];
    expect(activeRestaurantOffer(boston.special, new Date('2026-10-13T01:00:00Z'), 'America/New_York')).not.toBeNull();
    expect(activeRestaurantOffer(boston.special, new Date('2026-10-14T01:00:00Z'), 'America/New_York')).toBeNull();
  });
  it('enriches an existing venue without duplicating its standalone researched offers', () => {
    const sourceUrl = 'https://www.fortoaksd.com/';
    const offers = regionalRestaurantOffers([{ ...venue, sourceUrl }], [], '2026-10-07', 'san-diego');
    const fort = offers.filter((offer) => offer.name === venue.name);
    expect(fort).toHaveLength(2);
    expect(fort.every((offer) => offer.restaurantHref.startsWith('/pin/1/'))).toBe(true);
    expect(offers).toHaveLength(52);
  });
  it('provides at least fifty distinct highly rated next specials throughout the week in New York, LA, and San Diego', () => {
    for (const slug of ['new-york', 'los-angeles', 'san-diego']) {
      const city = RESTAURANT_REGIONS.find((region) => region.slug === slug)!;
      const offers = regionalRestaurantOffers([], [], '2026-10-08', slug);
      for (let day = 8; day <= 14; day++) {
        // Morning in all three cities, after late-night specials finish.
        const now = new Date(`2026-10-${String(day).padStart(2, '0')}T13:00:00Z`);
        const shown = restaurantOffersToShow(offers, now, city.timeZone);
        expect(shown.upcoming, slug).toBe(true);
        expect(shown.offers, slug).toHaveLength(slug === 'san-diego' ? 51 : 50);
        expect(new Set(shown.offers.map((offer) => offer.restaurantHref)).size, slug).toBe(slug === 'san-diego' ? 51 : 50);
        expect(shown.offers.every((offer) => offer.startsAt! > now.toISOString()), slug).toBe(true);
        expect(shown.offers.map((offer) => offer.startsAt)).toEqual(shown.offers.map((offer) => offer.startsAt).sort());
      }
    }
  });
  it('respects late Monday happy hours and Cloak + Petal holiday exclusions', () => {
    const offers = regionalRestaurantOffers([], [], '2026-10-07', 'san-diego');
    const at = new Date('2026-10-13T04:15:00Z'); // Monday 9:15 pm
    const laMesa = offers.find((offer) => offer.name === 'Brigantine La Mesa')!;
    const pointLoma = offers.find((offer) => offer.name === 'Brigantine Point Loma')!;
    expect(activeRestaurantOffer(laMesa.special, at, 'America/Los_Angeles')).toEqual({ end: '21:30' });
    expect(activeRestaurantOffer(pointLoma.special, at, 'America/Los_Angeles')).toBeNull();
    const cloak = offers.find((offer) => offer.name === 'Cloak + Petal')!;
    expect(cloak.special.availability?.excludedDates).toContain('2026-11-26');
    expect(activeRestaurantOffer(cloak.special, new Date('2026-11-27T00:00:00Z'), 'America/Los_Angeles')).toBeNull();
  });
  it('preserves The Prado’s extended Wednesday service and excludes its closed Monday', () => {
    const prado = regionalRestaurantOffers([], [], '2026-10-07', 'san-diego').find((offer) => offer.name === 'The Prado at Balboa Park')!;
    expect(activeRestaurantOffer(prado.special, new Date('2026-10-08T02:00:00Z'), 'America/Los_Angeles')).toEqual({ end: '20:00' });
    expect(activeRestaurantOffer(prado.special, new Date('2026-10-09T02:00:00Z'), 'America/Los_Angeles')).toBeNull();
    expect(activeRestaurantOffer(prado.special, new Date('2026-10-13T00:00:00Z'), 'America/Los_Angeles')).toBeNull();
  });
  it('keeps the new branch schedules, expiry, and holiday restrictions', () => {
    const la = regionalRestaurantOffers([], [], '2026-10-08', 'los-angeles');
    const bacari = la.find((offer) => offer.name === 'Bacari Sherman Oaks')!;
    expect(activeRestaurantOffer(bacari.special, new Date('2026-10-09T22:00:00Z'), 'America/Los_Angeles')).not.toBeNull();
    expect(activeRestaurantOffer(bacari.special, new Date('2026-10-12T22:00:00Z'), 'America/Los_Angeles')).toBeNull();
    const n10 = la.find((offer) => offer.name === 'N10 Restaurant')!;
    expect(activeRestaurantOffer(n10.special, new Date('2026-10-13T00:00:00Z'), 'America/Los_Angeles')).toBeNull();
    const sd = regionalRestaurantOffers([], [], '2026-10-08', 'san-diego');
    const witherby = sd.find((offer) => offer.name === 'Witherby')!;
    expect(activeRestaurantOffer(witherby.special, new Date('2026-10-30T22:00:00Z'), 'America/Los_Angeles')).not.toBeNull();
    expect(activeRestaurantOffer(witherby.special, new Date('2026-11-02T23:00:00Z'), 'America/Los_Angeles')).toBeNull();
    const afterExpiry = restaurantOffersToShow(sd, new Date('2026-11-02T14:00:00Z'), 'America/Los_Angeles');
    expect(afterExpiry.upcoming).toBe(true);
    expect(afterExpiry.offers).toHaveLength(50);
    expect(afterExpiry.offers.some((offer) => offer.name === 'Witherby')).toBe(false);
    for (const offer of [la.find((offer) => offer.name === 'Rock’N Fish')!, sd.find((offer) => offer.name === 'Il Fornaio - Del Mar')!]) {
      expect(offer.special.availability?.excludedDates).toContain('2026-11-26');
      expect(activeRestaurantOffer(offer.special, new Date('2026-11-27T00:00:00Z'), 'America/Los_Angeles')).toBeNull();
    }
  });
});
