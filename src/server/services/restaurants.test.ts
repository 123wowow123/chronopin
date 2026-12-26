import { afterEach, describe, expect, it, vi } from 'vitest';
import { regionalTopRestaurants, restaurantOf, restaurantGuideRegionSlugs } from './restaurants';
import { RESTAURANT_REGIONS } from '@/lib/restaurants';
import type { PinJson } from '@/lib/types';
import catalog from '@/server/data/regionalRestaurants.json';
import specials from '@/server/data/restaurantSpecials.json';
import { legacyRestaurantContent } from '../../../scripts/restaurants/seedContent';
import { restaurantSourceKey } from '@/lib/restaurantMenus';
const content = legacyRestaurantContent().map((profile, id) => ({ id, profile, enabled: true }));
const tileFor = (source: string) => content.find((record) => restaurantSourceKey(record.profile.pinSourceUrl) === restaurantSourceKey(source))?.profile.tile;
vi.mock('../model/restaurantContent', () => ({ listRestaurantContent: async ({ region }: { region?: string } = {}) => content.filter((record) => !region || record.profile.tile?.regionSlug === region) }));

const { findBySourceUrls, query, listSpecialVenues } = vi.hoisted(() => ({ findBySourceUrls: vi.fn(), query: vi.fn(), listSpecialVenues: vi.fn() }));
vi.mock('../model/restaurantSpecialVenue', () => ({ listSpecialVenues }));
listSpecialVenues.mockImplementation(async () => specials.map(({ regionSlug, ...profile }) => ({ regionSlug, profile })));
vi.mock('next/cache', () => ({ cacheLife: vi.fn(), cacheTag: vi.fn() }));
vi.mock('./cache', () => ({ TAGS: { timeline: 'timeline' } }));
vi.mock('../db', () => ({ query }));
vi.mock('../model/pins', () => ({ default: {} }));
vi.mock('../model/pin', () => ({ default: { findBySourceUrls } }));
afterEach(() => { vi.clearAllMocks(); vi.useRealTimers(); });

describe('regional restaurant data', () => {
  it('shows seeded Canadian guides in navigation and resolves their restaurant links', async () => {
    const canadian = catalog.filter((restaurant) => RESTAURANT_REGIONS.some((region) => region.country === 'Canada' && region.slug === restaurant.regionSlug));
    findBySourceUrls.mockResolvedValue(new Map(canadian.map((restaurant, index) => [restaurant.sourceUrl, { id: 93000 + index, title: restaurant.name }])));
    query.mockResolvedValue([]);
    const slugs = await restaurantGuideRegionSlugs();
    expect(slugs).toContain('toronto');
    expect(slugs).toContain('montreal');
    expect(slugs).toContain('vancouver');
    const toronto = await regionalTopRestaurants('toronto');
    expect(toronto.map((restaurant) => restaurant.name)).toEqual(['Alo', 'DaiLo', 'Richmond Station']);
    expect(toronto.every((restaurant) => restaurant.pinId >= 93000)).toBe(true);
  });
  it('discovers a newly managed city and removes it when its database offers disappear', async () => {
    findBySourceUrls.mockResolvedValue(new Map());
    query.mockResolvedValue([]);
    listSpecialVenues.mockResolvedValueOnce([{ regionSlug: 'vienna', profile: { specials: [{}] } }]).mockResolvedValueOnce([]);
    expect(await restaurantGuideRegionSlugs()).toContain('vienna');
    expect(await restaurantGuideRegionSlugs()).not.toContain('vienna');
  });
  it('excludes empty and expired guides while including live curated picks and visible openings', async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-10-07T12:00:00Z'));
    const paris = catalog.find((restaurant) => restaurant.regionSlug === 'paris' && restaurant.kind === 'top')!;
    findBySourceUrls.mockResolvedValue(new Map([[paris.sourceUrl, { id: 92000, title: paris.name }]]));
    query.mockResolvedValue([
      { city: 'San Antonio', day: '2026-01-01', dateConfidence: 'confirmed', sourceUrl: null },
      { city: 'Madrid', day: '2026-10-01', dateConfidence: 'confirmed', sourceUrl: null },
      { city: 'berlin', day: '2026-11-01', dateConfidence: 'estimated', sourceUrl: null },
      { city: 'Vienna', day: '2026-01-01', dateConfidence: 'estimated', sourceUrl: null },
    ]);
    const supported = new Set([
      ...RESTAURANT_REGIONS.filter((region) => (['United States', 'Mexico', 'New Zealand'].includes(region.country) && !['joshua-tree', 'flagstaff', 'edmonds-wa', 'rancho-santa-fe', 'comfort-tx', 'abita-springs', 'west-jefferson-nc', 'lovettsville-va', 'leonardtown', 'koloa-hi', 'homer-ak', 'coupeville', 'dunsmuir', 'enterprise-or', 'dorset-vt', 'waitsfield-vt', 'rockport-me', 'blue-hill-me', 'talkeetna', 'petoskey', 'cooperstown', 'meredith-nh', 'ogunquit', 'wallace-id', 'ely-mn', 'cashiers-nc', 'palmetto-bluff', 'kiawah-island', 'new-paltz', 'skytop-pa', 'ponte-vedra-beach', 'dayton-or', 'bow-wa', 'walland-tn', 'russell-nz', 'clyde-nz', 'matakana', 'greytown-nz', 'whitianga', 'lewiston-id', 'brenham-tx', 'hailey-id', 'kanab', 'manitou-springs', 'berkeley-springs', 'taxco', 'winona-mn', 'fish-creek-wi', 'sister-bay', 'harbor-springs', 'put-in-bay', 'oberlin', 'stonington', 'millbrook-ny', 'littleton-nh', 'akaroa', 'harrisonburg', 'litchfield', 'lawrence-ks', 'sewanee', 'midway-ky', 'berea-ky', 'sisters-or', 'jerome-az', 'torrey-ut', 'sheridan-wy', 'dahlonega', 'lynden', 'sonora-ca', 'farmville-va', 'wilson-nc', 'ocracoke', 'quakertown', 'tucson', 'portland', 'denver', 'new-orleans', 'cancun', 'charleston', 'santa-fe', 'savannah', 'salt-lake-city', 'minneapolis', 'napa', 'santa-barbara', 'sedona', 'asheville', 'maui', 'cabo-san-lucas', 'oaxaca', 'key-west', 'san-juan', 'monterey', 'park-city', 'aspen', 'puerto-vallarta', 'tulum', 'portland-me', 'queenstown', 'kauai', 'sonoma', 'bozeman', 'jackson-hole', 'kansas-city', 'memphis', 'newport', 'anchorage', 'carmel', 'bend', 'san-miguel-de-allende', 'st-augustine', 'scottsdale', 'telluride', 'burlington', 'bar-harbor', 'kona', 'lake-tahoe', 'vail', 'breckenridge', 'playa-del-carmen', 'st-petersburg', 'sarasota', 'marthas-vineyard', 'nantucket', 'st-louis', 'madison', 'milwaukee', 'destin', 'louisville', 'cincinnati', 'detroit', 'naples-fl', 'palm-beach', 'pittsburgh', 'annapolis', 'providence', 'albuquerque', 'oklahoma-city', 'omaha', 'birmingham', 'indianapolis', 'greenville', 'cleveland', 'durham', 'buffalo', 'raleigh', 'richmond', 'baltimore', 'mendocino', 'san-luis-obispo', 'sun-valley', 'missoula', 'rapid-city', 'galveston', 'biloxi', 'hilton-head', 'cape-cod', 'el-paso', 'bentonville', 'chattanooga', 'lexington', 'knoxville', 'charlottesville', 'wilmington', 'hudson', 'saratoga-springs', 'stowe', 'kennebunkport', 'reno', 'boise', 'sioux-falls', 'des-moines', 'clearwater', 'tampa', 'myrtle-beach', 'virginia-beach', 'bellingham', 'tacoma', 'corpus-christi', 'wichita', 'fargo', 'pensacola', 'rochester-ny', 'ithaca', 'fayetteville', 'baton-rouge', 'mobile', 'ann-arbor', 'lancaster-pa', 'outer-banks', 'big-sur', 'hood-river', 'paso-robles', 'walla-walla', 'door-county', 'amelia-island', 'st-simons-island', 'portsmouth-nh', 'camden-me', 'san-juan-islands', 'half-moon-bay', 'leavenworth', 'ojai', 'laguna-beach', 'whitefish', 'durango', 'taos', 'marfa', 'traverse-city', 'cape-may', 'mystic', 'santa-cruz', 'malibu', 'newport-beach', 'saugatuck', 'berkshires', 'new-haven', 'woodstock-vt', 'block-island', 'olympia', 'palm-desert', 'boulder', 'fort-collins', 'colorado-springs', 'lubbock', 'waco', 'bloomington-in', 'athens-ga', 'columbia-sc', 'roanoke', 'chapel-hill', 'fredericksburg-va', 'albany', 'hanover', 'napier', 'encinitas', 'prescott', 'champaign', 'macon', 'winston-salem', 'greensboro', 'ashland-or', 'santa-monica', 'long-beach', 'pasadena', 'spokane', 'syracuse', 'princeton', 'asbury-park', 'salem-ma', 'provincetown', 'ventura', 'montclair', 'jersey-city', 'hartford', 'corvallis', 'st-helena', 'riverside', 'stillwater-mn', 'state-college', 'harrisburg', 'bethlehem-pa', 'rhinebeck', 'brattleboro', 'rockland-me', 'calistoga', 'mill-valley', 'cambria', 'los-olivos', 'dripping-springs', 'hot-springs-ar', 'tybee-island', 'beaufort-sc', 'jupiter-fl', 'alexandria-va', 'rehoboth-beach', 'pismo-beach', 'ouray', 'crested-butte', 'steamboat-springs', 'lafayette-la', 'lake-geneva', 'mackinac-island', 'yellow-springs', 'skaneateles', 'montpelier', 'east-hampton', 'watch-hill', 'boothbay-harbor', 'waiheke-island', 'wanaka', 'nelson-nz', 'bodega-bay', 'seaside-fl', 'apalachicola', 'staunton-va', 'valle-de-guadalupe', 'sayulita', 'cozumel', 'chelan', 'mount-dora', 'gettysburg', 'kennett-square', 'west-chester-pa', 'beacon-ny', 'st-thomas', 'st-john', 'st-croix', 'oakland', 'saratoga-ca', 'los-gatos', 'aptos', 'los-alamos', 'dana-point', 'la-jolla', 'del-mar', 'healdsburg', 'san-rafael', 'berkeley', 'menlo-park', 'san-mateo', 'redwood-city', 'manhattan-beach', 'west-hollywood', 'costa-mesa', 'yachats', 'newberg', 'anacortes', 'gig-harbor', 'kirkland', 'culver-city', 'beverly-hills', 'franklin-tn', 'pigeon-forge', 'gatlinburg', 'geneva-ny', 'allentown', 'westport-ct', 'brookline-ma', 'cambridge-ma', 'newburyport', 'st-george-ut', 'springdale', 'tubac', 'grand-junction', 'buena-vista-co', 'golden-co', 'jekyll-island', 'sea-island', 'williamsburg', 'beaufort-nc', 'grapevine', 'round-top', 'dubuque', 'marquette', 'south-haven', 'holland-mi', 'red-bank', 'saugerties', 'tarrytown', 'anna-maria-island', 'venice-fl', 'captiva', 'islamorada', 'coconut-grove', 'surfside-fl', 'pacifica', 'tiburon', 'yountville', 'burlingame', 'pacific-grove', 'nevada-city', 'solvang', 'santa-ynez', 'san-juan-capistrano', 'oceanside', 'solana-beach', 'chatham-ma', 'chico', 'redondo-beach', 'sanibel', 'frederick-md', 'north-conway', 'bainbridge-island', 'big-bear-lake', 'julian-ca', 'fairhope', 'sebastopol', 'san-anselmo', 'larkspur', 'los-altos', 'trinidad-ca', 'tahoe-city', 'rancho-mirage', 'la-quinta', 'highlands-nc', 'blowing-rock', 'great-barrington', 'bennington-vt', 'old-saybrook', 'hanover-nh', 'kittery', 'falmouth-ma', 'fairfield-ct', 'west-hartford', 'guilford-ct', 'bridgehampton', 'arrowtown', 'martinborough', 'bayfield-wi', 'arroyo-grande', 'sausalito', 'capitola', 'murphys-ca', 'mammoth-lakes', 'chagrin-falls', 'concord-nh', 'damariscotta', 'mcminnville', 'laramie', 'custer-sd', 'gruene', 'decorah', 'hermann-mo', 'leesburg-va', 'smithfield-va', 'elk-ca', 'occidental-ca', 'moss-landing', 'grass-valley', 'corona-del-mar', 'lockhart-tx', 'taylor-tx', 'ocean-city-nj', 'glen-ellen', 'danville-ca', 'winters-ca', 'livermore', 'oakhurst-ca', 'placerville', 'south-lake-tahoe', 'carlsbad', 'idyllwild', 'atascadero', 'washington-va', 'warrenton-va', 'irvington-va', 'fenwick-island', 'summit-nj', 'ridgewood-nj', 'vicksburg', 'clarksdale', 'gulf-shores', 'frankfort-mi', 'suttons-bay', 'bardstown', 'granville-oh', 'bluffton-sc', 'pawleys-island', 'folly-beach', 'sullivans-island', 'murrells-inlet', 'duck-nc', 'kitty-hawk', 'fort-walton-beach', 'st-pete-beach', 'crystal-river', 'daytona-beach', 'guerneville', 'coronado', 'fernandina-beach', 'delray-beach', 'greenwich-ct', 'new-canaan', 'narragansett', 'marblehead', 'cold-spring-ny', 'lake-george', 'san-clemente', 'ketchum', 'cocoa-beach', 'coral-gables', 'blenheim-nz', 'orange-beach', 'longboat-key', 'marco-island', 'mount-pleasant-sc', 'chadds-ford', 'bethany-beach', 'shelter-island', 'montauk', 'south-kingstown', 'cohasset', 'plymouth-ma', 'vineyard-haven', 'oak-bluffs', 'edgartown', 'haleiwa', 'wailea', 'waimea-hi', 'sitka', 'dunedin-fl', 'stuart-fl', 'port-aransas', 'alys-beach', 'rosemary-beach', 'middleburg-va', 'gilbert-az', 'lincoln-ne', 'college-station', 'little-rock', 'galena-il', 'jackson-ms', 'huntsville', 'montgomery', 'ocala', 'lakeland', 'morgantown', 'larchmont', 'redding', 'sunnyvale', 'campbell-ca', 'santa-maria', 'yakima', 'wenatchee', 'calabasas', 'kalispell', 'ogden', 'norman-ok', 'cedar-rapids', 'peoria', 'akron', 'st-charles-il', 'lake-forest-il', 'oak-park-il', 'evanston', 'roswell-ga', 'reston', 'falls-church', 'norfolk', 'wayne-pa', 'ardmore-pa', 'haddonfield', 'chevy-chase', 'silver-spring', 'columbia-md', 'phoenixville', 'collingswood', 'bernardsville', 'bronxville', 'garden-city-ny', 'stamford', 'huntington-ny', 'swampscott', 'woodinville', 'redmond-wa', 'folsom', 'frisco-co', 'silverthorne', 'branson', 'georgetown-tx', 'mckinney', 'northville', 'hendersonville-nc', 'cleveland-heights', 'sanford-fl', 'davidson-nc', 'cary-nc', 'glen-ellyn', 'hinsdale', 'la-grange-il', 'glencoe-il', 'homewood-al', 'novato', 'woodside-ca', 'portola-valley', 'fullerton', 'scituate', 'port-angeles', 'dundee-or', 'oro-valley', 'cody-wy', 'montrose-co', 'ruidoso', 'morrison-co', 'orcutt', 'encino', 'alhambra', 'smyrna-ga', 'canton-ga', 'dunwoody', 'thomasville-ga', 'valdosta', 'estero', 'winter-haven', 'titusville-fl', 'key-biscayne', 'aventura', 'hollywood-fl', 'pompano-beach', 'deerfield-beach', 'boynton-beach', 'havre-de-grace', 'occoquan', 'rockville', 'suffolk-va', 'yorktown-va', 'edgewater-nj', 'nashua', 'lowell-ma', 'milton-ga', 'pinehurst', 'southern-pines', 'alpine-tx', 'banner-elk', 'camden-sc', 'big-sky', 'shepherdstown', 'chincoteague', 'phoenicia', 'port-washington', 'riverhead', 'northampton', 'gloucester', 'walnut-creek', 'amarillo', 'ames', 'wayzata', 'tuscaloosa', 'sewickley', 'hershey', 'easton-pa', 'san-marcos-tx', 'cedar-park', 'southlake', 'covington-ky', 'johnson-city', 'bismarck', 'la-crosse', 'baileys-harbor', 'gainesville-fl', 'fremont-ca', 'roseville-ca', 'vestavia-hills', 'southampton', 'water-mill', 'sandwich-ma', 'wellfleet', 'tabernash', 'idaho-springs', 'nederland-co', 'monroe-la', 'reading-pa', 'newburgh', 'conway-ar', 'wauwatosa', 'spanish-fort', 'plant-city', 'new-smyrna-beach', 'matthews-nc', 'pittsboro', 'new-albany-in', 'north-ridgeville', 'ketchikan', 'bandon', 'depoe-bay', 'buffalo-gap', 'granbury', 'towson', 'newport-news', 'atlantic-city', 'new-brunswick', 'moscow-id', 'wichita-falls', 'olathe', 'joliet', 'carlisle-pa', 'bay-shore', 'rutland-vt', 'killington', 'middletown-ct', 'somerville-ma', 'augusta-me', 'new-plymouth', 'havelock-north'].includes(region.slug)) || ['osaka', 'kyoto', 'tokyo'].includes(region.slug)).map((region) => region.slug),
      'madrid', 'paris', 'berlin',
      'kaohsiung', 'taichung', 'taipei',
    ]);
    expect(await restaurantGuideRegionSlugs()).toEqual(RESTAURANT_REGIONS.filter((region) => supported.has(region.slug)).map((region) => region.slug));
    expect(query.mock.calls[0][0]).toContain('"utcDeletedDateTime" IS NULL');
    expect(query.mock.calls[0][0]).toContain("'Restaurant Opening'");
    expect(query.mock.calls[0][0]).toContain("'Food'");
  });

  it('keeps a verified month opening available only while it is within the guide window', async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-10-07T12:00:00Z'));
    const opening = catalog.find((restaurant) => restaurant.regionSlug === 'barcelona' && restaurant.slug === 'mineral')!;
    findBySourceUrls.mockResolvedValue(new Map());
    query.mockResolvedValue([{ city: 'Barcelona', day: opening.day, dateConfidence: 'estimated', sourceUrl: opening.sourceUrl }]);
    expect(await restaurantGuideRegionSlugs()).toContain('barcelona');
    vi.setSystemTime(new Date('2027-10-07T12:00:00Z'));
    expect(await restaurantGuideRegionSlugs()).not.toContain('barcelona');
  });

  it('resolves European curated picks through real pins and preserves their photos', async () => {
    const tops = catalog.filter((restaurant) => restaurant.regionSlug === 'paris' && restaurant.kind === 'top');
    findBySourceUrls.mockResolvedValue(new Map(tops.map((restaurant, index) => [restaurant.sourceUrl, { id: 92000 + index, title: restaurant.name }])));
    const restaurants = await regionalTopRestaurants('paris');
    expect(restaurants).toHaveLength(3);
    expect(restaurants.every((restaurant) => restaurant.pinId >= 92000 && restaurant.image?.startsWith('https://chronopin.blob.core.windows.net/thumb/restaurant-images/paris/top/'))).toBe(true);
    expect(restaurants.every((restaurant) => restaurant.recognition === 'Chronopin selection')).toBe(true);
  });
  it('keeps an estimated European target upcoming and an independently verified month opening new', () => {
    const pinFor = (slug: string) => {
      const row = catalog.find((restaurant) => restaurant.regionSlug === 'berlin' && restaurant.slug === slug)
        ?? catalog.find((restaurant) => restaurant.regionSlug === 'barcelona' && restaurant.slug === slug)!;
      return { id: 1, title: row.name, sourceUrl: row.sourceUrl, utcStartDateTime: `${row.day}T00:00:00Z`, dateConfidence: row.dateConfidence } as PinJson;
    };
    expect(restaurantOf(pinFor('blue-pearl'), 'Berlin', tileFor(pinFor('blue-pearl').sourceUrl!))).toMatchObject({ confirmed: false, dateLabel: 'Nov 2026', neighborhood: 'Nikolaiviertel' });
    expect(restaurantOf(pinFor('mineral'), 'Barcelona', tileFor(pinFor('mineral').sourceUrl!))).toMatchObject({ confirmed: true, dateLabel: 'Sep 2026', cuisine: 'Catalan' });
  });
  it('includes a sourced price tier on opening cards without assigning unknown venues a default', () => {
    const restaurant = catalog.find((row) => row.slug === 'one-bryant-park')!;
    const pin = { id: 1, title: restaurant.name, sourceUrl: restaurant.sourceUrl, utcStartDateTime: `${restaurant.day}T00:00:00Z` } as PinJson;
    expect(restaurantOf(pin, 'New York', tileFor(pin.sourceUrl!))?.priceRange).toBe('$$$');
    expect(restaurantOf({ ...pin, sourceUrl: 'https://example.com/unverified' }, 'New York')?.priceRange).toBeUndefined();
  });

  it('uses the requested city as a fallback and excludes city tags from neighborhoods', () => {
    const pin = { id: 1, title: 'An opening', utcStartDateTime: '2026-10-31T00:00:00Z', tags: [{ name: 'New York' }, { name: 'Restaurant' }, { name: 'Food' }, { name: 'French' }, { name: 'Restaurant Opening' }, { name: 'West Village' }] } as PinJson;
    expect(restaurantOf(pin, 'New York', tileFor(pin.sourceUrl!))).toMatchObject({ neighborhood: 'West Village', cuisine: 'French' });
    expect(restaurantOf({ ...pin, tags: [{ name: 'Los Angeles', kind: 'topic', source: 'user' }] }, 'Los Angeles')?.neighborhood).toBe('Los Angeles');
  });

  it('resolves top card links with database IDs and excludes unavailable pins', async () => {
    const tops = catalog.filter((restaurant) => restaurant.regionSlug === 'new-york' && restaurant.kind === 'top');
    findBySourceUrls.mockResolvedValue(new Map([[tops[0].sourceUrl, { id: 91234, title: 'A renamed restaurant guide' }]]));
    const restaurants = await regionalTopRestaurants('new-york');
    expect(findBySourceUrls).toHaveBeenCalledWith(tops.map((restaurant) => restaurant.sourceUrl));
    expect(restaurants).toHaveLength(1);
    expect(restaurants[0]).toMatchObject({ name: 'Le Bernardin', pinId: 91234, pinTitle: 'A renamed restaurant guide', regionSlug: 'new-york' });
  });

  it('separates a verified opening month from an exact opening date', () => {
    const restaurant = catalog.find((row) => row.slug === 'grandioso')!;
    const pin = { id: 1, title: restaurant.name, sourceUrl: restaurant.sourceUrl, utcStartDateTime: `${restaurant.day}T00:00:00Z`, dateConfidence: 'estimated', dateConfidenceReasoning: restaurant.dateConfidenceReasoning } as PinJson;
    expect(restaurantOf(pin, 'Phoenix', tileFor(pin.sourceUrl!))).toMatchObject({ confirmed: true, estimated: true, dateLabel: 'Sep 2026' });
    expect(restaurantOf({ ...pin, utcStartDateTime: '2026-11-30T00:00:00Z' }, 'Phoenix', tileFor(pin.sourceUrl!))?.confirmed).toBe(false);
    const planned = catalog.find((row) => row.slug === 'casa-pio')!;
    expect(restaurantOf({ ...pin, sourceUrl: planned.sourceUrl }, 'Dallas', tileFor(planned.sourceUrl))?.confirmed).toBe(false);
  });
});
