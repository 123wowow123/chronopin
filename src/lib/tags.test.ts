import { describe, expect, it } from 'vitest';
import { THREAD_TAG, CONSTRUCTION_STATUS_TAGS, RESERVED_TAGS, isStoredSiteTag, autoTags, awardTag, awardTagsInText, cleanTag, marketTags, cloudSteps, cloudTags, nominationTag, parseTags, reservedName, reservedPicked, reservedSuggestions, reservedTag, reservedValues, splitTags, tagKind, tagParent, groupTags, groupSelection, tagGroupPatterns, tagMembers, PREDICTED_TAG, isPredictedPin, movedTagSlug, uniqueTags } from './tags';

describe('cleanTag', () => {
  it('trims, drops a leading # and double quotes', () => {
    expect(cleanTag('  #Studio   Ghibli ')).toBe('Studio Ghibli');
    expect(cleanTag('"Artemis"')).toBe('Artemis');
    expect(cleanTag('  ')).toBeNull();
    expect(cleanTag(3)).toBeNull();
  });

  it('caps the length', () => {
    expect(cleanTag('x'.repeat(200))!.length).toBe(80);
  });
});

describe('parseTags', () => {
  it('leaves a body without tags alone', () => {
    expect(parseTags(undefined)).toBeUndefined();
    expect(parseTags(null)).toBeUndefined();
  });

  it('takes an array, a comma list or tag objects, without repeats', () => {
    expect(parseTags(['Artemis', 'artemis', ' NASA '])).toEqual(['Artemis', 'NASA']);
    expect(parseTags('Artemis, Moon,,')).toEqual(['Artemis', 'Moon']);
    expect(parseTags([{ name: 'Moon', kind: 'topic' }])).toEqual(['Moon']);
    expect(parseTags([])).toEqual([]);
  });

  it('keeps at most 20', () => {
    expect(parseTags(Array.from({ length: 30 }, (_, i) => `t${i}`))).toHaveLength(20);
  });
});

describe('splitTags', () => {
  it('splits on commas and new lines', () => {
    expect(splitTags('a, b\nc')).toEqual(['a', 'b', 'c']);
  });
});

describe('tagKind', () => {
  it('knows an award', () => {
    expect(tagKind('Tokyo Anime Award Festival 2024')).toBe('award');
    expect(tagKind('97th Academy Awards')).toBe('award');
    expect(tagKind('Japan Academy Film Prize 2025')).toBe('award');
    expect(tagKind('Studio Ghibli')).toBe('topic');
  });

  it('knows a category by its name on the list', () => {
    expect(tagKind('Anime')).toBe('category');
    expect(tagKind('astronomy')).toBe('category');
  });

  // PinTagView (0063) writes the thread tag's kind itself; it has to be the
  // one this file would give the same name.
  it('agrees with the kind the thread tag is derived with', () => {
    expect(tagKind(THREAD_TAG)).toBe('reserved');
    expect(tagKind(PREDICTED_TAG)).toBe('reserved');
  });

  it('knows the site keeps the confidence filters to itself', () => {
    expect(tagKind('Estimated')).toBe('reserved');
    expect(tagKind('low confidence')).toBe('reserved');
    expect(tagKind('Estimated delivery')).toBe('topic');
  });
});

describe('reserved filters', () => {
  it('leads with the stored site tags (construction statuses, Rumor, Seasonal), then Thread, and keeps them searchable as tags', () => {
    expect(RESERVED_TAGS.slice(0, CONSTRUCTION_STATUS_TAGS.length + 3).map((r) => r.name)).toEqual([...CONSTRUCTION_STATUS_TAGS, 'Rumor', 'Seasonal', 'Thread']);
    for (const name of CONSTRUCTION_STATUS_TAGS) {
      expect(isStoredSiteTag(name.toLowerCase())).toBe(true);
      expect(reservedTag(name)).toMatchObject({ field: 'tag', value: name, stored: true });
      expect(tagKind(name)).toBe('topic');
    }
    expect(reservedPicked({ tags: ['Completed', 'thread', 'In Progress', 'Proposed', 'withdrawn'], confidences: [], confidenceBands: [] }))
      .toEqual(['Proposed', 'In Progress', 'Completed', 'Withdrawn', 'Thread']);
    expect(reservedSuggestions('in pro').map((r) => r.name)).toContain('In Progress');
  });

  it('writes the term a pick stands for', () => {
    expect(reservedTag('Thread')).toMatchObject({ field: 'tag', value: 'Thread' });
    expect(reservedTag('Predicted')).toMatchObject({ field: 'tag', value: 'Predicted', icon: 'sparkle' });
    expect(reservedTag('estimated')).toMatchObject({ field: 'confidence', value: 'estimated' });
    expect(reservedTag('High confidence')).toMatchObject({ field: 'confidence', value: 'high' });
    expect(reservedTag('Studio Ghibli')).toBeUndefined();
  });

  // The counts come back as the database spells them, the badge's UNVERIFIED
  // among them ("unknown"), and as a band's own name.
  it('names a level and a band from what was counted', () => {
    expect(reservedName('confidence', 'unknown')).toBe('Unverified');
    expect(reservedName('confidence', 'delayed')).toBe('Delayed');
    expect(reservedName('band', 'medium')).toBe('Medium confidence');
    expect(reservedName('confidence', 'nonsense')).toBeUndefined();
  });

  it('takes a level back out in either spelling', () => {
    expect(reservedValues(reservedTag('Unverified')!)).toEqual(['unverified', 'unknown']);
    expect(reservedValues(reservedTag('Delayed')!)).toEqual(['delayed']);
    expect(reservedValues(reservedTag('Predicted')!)).toEqual(['Predicted']);
  });

  it('reads what a query already picked, in the order they are shown', () => {
    expect(reservedPicked({ tags: ['Thread', 'Predicted', 'Artemis'], confidences: ['unknown'], confidenceBands: ['low'] })).toEqual(['Thread', 'Predicted', 'Unverified', 'Low confidence']);
    expect(reservedPicked({ tags: ['Artemis'], confidences: [], confidenceBands: [] })).toEqual([]);
  });

  it('suggests the filters a typed word starts', () => {
    expect(reservedSuggestions('thr').map((r) => r.name)).toEqual(['Thread']);
    expect(reservedSuggestions('pred').map((r) => r.name)).toEqual(['Predicted']);
    expect(reservedSuggestions('conf').map((r) => r.name)).toEqual(['Confirmed', 'High confidence', 'Medium confidence', 'Low confidence']);
    expect(reservedSuggestions('low conf').map((r) => r.name)).toEqual(['Low confidence']);
    expect(reservedSuggestions('ghibli')).toEqual([]);
    // One letter says too little to push four of these over the tags.
    expect(reservedSuggestions('c')).toEqual([]);
    expect(reservedSuggestions(' ')).toEqual([]);
  });
});

describe('awardTag', () => {
  it('is the body and year', () => {
    expect(awardTag({ body: 'Tokyo Anime Award Festival', year: 2024 })).toBe('Tokyo Anime Award Festival 2024');
  });
});

describe('awardTagsInText', () => {
  it('finds an award with its year on either side', () => {
    expect(awardTagsInText('Frieren won Anime of the Year at the 2024 Crunchyroll Anime Awards.')).toEqual(['Crunchyroll Anime Awards 2024']);
    expect(awardTagsInText('It took the Grand Prize at the Tokyo Anime Award Festival 2024.')).toEqual(['Tokyo Anime Award Festival 2024']);
    expect(awardTagsInText('Winner of the Japan Academy Film Prize 2025 for Animation of the Year')).toEqual(['Japan Academy Film Prize 2025']);
  });

  it('finds an edition by its ordinal, as its year for a yearly body', () => {
    // A nomination is its own tag ("... Nominee").
    expect(awardTagsInText('It was nominated at the 97th Academy Awards.')).toEqual(['Academy Awards 2025 Nominee']);
    expect(awardTagsInText('It won Best Action at the 8th Crunchyroll Anime Awards.')).toEqual(['Crunchyroll Anime Awards 2024']);
    expect(awardTagsInText('It won the 10th Next Manga Award.')).toEqual(['10th Next Manga Award']);
  });

  it('reads summary HTML', () => {
    expect(awardTagsInText('<ul><li>Won at the Annie Awards 2023</li><li>Premiered at the Cannes Film Festival 2025</li></ul>')).toEqual([
      'Annie Awards 2023',
      'Cannes Film Festival 2025',
    ]);
  });

  it('keeps the name of The Game Awards', () => {
    expect(awardTagsInText('It won Game of the Year at The Game Awards 2024.')).toEqual(['The Game Awards 2024']);
  });

  it('skips awards with no year or edition, and festivals that give none', () => {
    expect(awardTagsInText('The studio said the Award was great. Coachella Festival 2024 lineup. Won an award in 2024.')).toEqual([]);
    expect(awardTagsInText('A Crunchyroll Anime Awards favourite.')).toEqual([]);
    expect(awardTagsInText(null)).toEqual([]);
  });
});

describe('the cloud', () => {
  const counts = [
    { name: 'Crunchyroll Anime Awards 2025', kind: 'award' as const, count: 120 },
    { name: 'Artemis', kind: 'topic' as const, count: 3 },
    { name: 'Moon', kind: 'topic' as const, count: 1 },
  ];

  it('sizes by count on a log scale', () => {
    const steps = cloudSteps(counts);
    expect(steps.get('crunchyroll anime awards 2025')).toBe(5);
    expect(steps.get('moon')).toBe(1);
    expect(steps.get('artemis')).toBeGreaterThan(1);
    expect(cloudSteps([counts[1]]).get('artemis')).toBe(3);
    expect(cloudSteps(counts, 8).get('crunchyroll anime awards 2025')).toBe(8);
    expect(cloudSteps([counts[1]], 8).get('artemis')).toBe(4);
  });

  it('shows the busiest and anything picked, picked first, by name', () => {
    expect(cloudTags(counts, [], 2).map((t) => t.name)).toEqual(['Artemis', 'Crunchyroll Anime Awards 2025']);
    expect(cloudTags(counts, ['moon', 'Gone'], 2).map((t) => [t.name, t.count])).toEqual([
      ['Gone', 0],
      ['Moon', 1],
      ['Artemis', 3],
      ['Crunchyroll Anime Awards 2025', 120],
    ]);
  });
});

describe('nomination tags', () => {
  it('names a body and year the work was only nominated in', () => {
    expect(nominationTag({ body: 'Crunchyroll Anime Awards', year: 2024 })).toBe('Crunchyroll Anime Awards 2024 Nominee');
  });

  it('is its own kind, typed or derived', () => {
    expect(tagKind('Crunchyroll Anime Awards 2024 Nominee')).toBe('nomination');
    expect(tagKind('Oscar nominee')).toBe('nomination');
    expect(tagKind('Crunchyroll Anime Awards 2024')).toBe('award');
    expect(tagKind('Nominees of the year list')).toBe('topic');
  });
});

describe('nominations in prose', () => {
  it('tags a nomination as one, and a win as a win', () => {
    expect(awardTagsInText('Nominated for Best Action at the 8th Crunchyroll Anime Awards in 2024.')).toEqual(['Crunchyroll Anime Awards 2024 Nominee']);
    expect(awardTagsInText('Won Anime of the Year at the 4th Crunchyroll Anime Awards.')).toEqual(['Crunchyroll Anime Awards 2020']);
    expect(awardTagsInText('It was nominated in 2023. It won the 2024 Crunchyroll Anime Awards.')).toEqual(['Crunchyroll Anime Awards 2024']);
    expect(awardTagsInText('It won Best Score and was nominated at the 2025 Crunchyroll Anime Awards.')).toEqual(['Crunchyroll Anime Awards 2025 Nominee']);
  });
});


describe('marketTags', () => {
  it('names the exchanges a pin links a market on, once each', () => {
    expect(marketTags({ sourceUrl: 'https://kalshi.com/markets/kxfed/fed-meeting/KXFED-26OCT' })).toEqual(['Prediction Market', 'Kalshi']);
    expect(
      marketTags({
        sourceUrl: 'https://polymarket.com/event/fed-decision-in-october',
        references: [{ url: 'https://polymarket.com/event/other' }, { url: 'https://polymarket.us/event/nba-finals' }, { url: 'https://example.com/news' }],
      }),
    ).toEqual(['Prediction Market', 'Polymarket', 'Polymarket US']);
    expect(marketTags({ sourceUrl: 'https://kalshi.com/about', references: null })).toEqual([]);
  });

  it('joins the award tags in autoTags', () => {
    expect(autoTags({ description: 'It won the 2024 Crunchyroll Anime Awards.', sourceUrl: 'https://kalshi.com/markets/kxoscar' })).toEqual(['Crunchyroll Anime Awards 2024', 'Prediction Market', 'Kalshi']);
  });

  it('adds Predicted tag when dateConfidence is estimated and market refs exist', () => {
    expect(
      autoTags({
        sourceUrl: 'https://polymarket.com/event/next-gemini-flash-model-3pt9-released-byptptpt',
        dateConfidence: 'estimated',
      }),
    ).toEqual(['Prediction Market', 'Polymarket', PREDICTED_TAG]);

    expect(
      autoTags({
        sourceUrl: 'https://polymarket.com/event/next-gemini-flash-model-3pt9-released-byptptpt',
        dateConfidence: 'exact',
      }),
    ).toEqual(['Prediction Market', 'Polymarket']);
  });

  it('detects predicted pins via isPredictedPin', () => {
    expect(isPredictedPin({ tags: [{ name: 'Topic' }, { name: PREDICTED_TAG }] })).toBe(true);
    expect(isPredictedPin({ tags: [{ name: 'Topic' }] })).toBe(false);
    expect(isPredictedPin({ tags: null })).toBe(false);
    expect(isPredictedPin({ dateConfidence: 'estimated', sourceUrl: 'https://polymarket.com/event/xyz' })).toBe(true);
    expect(isPredictedPin({ dateConfidence: 'exact', sourceUrl: 'https://polymarket.com/event/xyz' })).toBe(false);
    expect(isPredictedPin({ dateConfidence: 'estimated', sourceUrl: 'https://example.com/news' })).toBe(false);
  });
});

describe('tag groups', () => {
  it('wraps award years and nominations into their body', () => {
    expect(tagParent('Crunchyroll Anime Awards 2024 Nominee')).toBe('Crunchyroll Anime Awards');
    expect(tagParent('Crunchyroll Anime Awards 2024')).toBe('Crunchyroll Anime Awards');
    expect(tagParent('Crunchyroll Anime Awards')).toBeNull();
    expect(tagParent('Kalshi')).toBe('Prediction Market');
    expect(tagParent('Artemis')).toBeNull();
  });

  it('groups only two or more, keeping the members', () => {
    const counts = [
      { name: 'Crunchyroll Anime Awards 2024', kind: 'award' as const, count: 3 },
      { name: 'Crunchyroll Anime Awards 2023 Nominee', kind: 'nomination' as const, count: 2 },
      { name: 'Lone Awards 2020', kind: 'award' as const, count: 1 },
      { name: 'Artemis', kind: 'topic' as const, count: 5 },
    ];
    const grouped = groupTags(counts);
    expect(grouped.map((g) => g.name)).toEqual(['Lone Awards 2020', 'Artemis', 'Crunchyroll Anime Awards']);
    expect(grouped[2]).toMatchObject({ count: 5, kind: 'award' });
    expect(grouped[2].members).toHaveLength(2);
  });

  it('puts every other entry under the category most of its pins carry and promotes missing categories', () => {
    const counts = [
      { name: 'Anime', kind: 'category' as const, count: 650 },
      { name: 'Movie', kind: 'category' as const, count: 20 },
      { name: 'Audio', kind: 'category' as const, count: 50 },
      { name: 'Crunchyroll Anime Awards 2024', kind: 'award' as const, count: 3, category: 'Anime' },
      { name: 'Crunchyroll Anime Awards 2023 Nominee', kind: 'nomination' as const, count: 2, category: 'Anime' },
      { name: 'Studio Ghibli', kind: 'topic' as const, count: 4, category: 'Movie' },
      { name: 'Artemis', kind: 'topic' as const, count: 5, category: 'Space' },
      { name: 'Prediction Market', kind: 'topic' as const, count: 2, category: null },
    ];
    const grouped = groupTags(counts);
    // Only categories are returned: Artemis promotes Space to a category group, and Prediction Market (no category) is left out.
    expect(grouped.map((g) => g.name)).toEqual(['Anime', 'Movie', 'Audio', 'Space']);
    expect(grouped.every((g) => g.kind === 'category')).toBe(true);
    const space = grouped.find((g) => g.name === 'Space')!;
    expect(space.count).toBe(5);
    expect(space.members!.map((m) => m.name)).toEqual(['Artemis']);
    const anime = grouped.find((g) => g.name === 'Anime')!;
    // A category counts its own pins, and wraps the award body's group.
    expect(anime.count).toBe(650);
    expect(anime.members!.map((m) => m.name)).toEqual(['Crunchyroll Anime Awards']);
    expect(tagMembers(anime).map((m) => m.name)).toEqual(['Crunchyroll Anime Awards', 'Crunchyroll Anime Awards 2024', 'Crunchyroll Anime Awards 2023 Nominee']);
    // One with nothing under it stays a lone tag.
    expect(grouped.find((g) => g.name === 'Audio')!.members).toBeUndefined();
    // Picking a year reads as picking its body and its category.
    expect(groupSelection(grouped, ['Crunchyroll Anime Awards 2024'])).toEqual(expect.arrayContaining(['Crunchyroll Anime Awards', 'Anime']));
  });

  it('makes a group name match its members in search', () => {
    const [re] = tagGroupPatterns(['Crunchyroll Anime Awards']);
    const rx = new RegExp(re, 'i');
    expect(rx.test('Crunchyroll Anime Awards 2024 Nominee')).toBe(true);
    expect(rx.test('Crunchyroll Anime Awards Extra')).toBe(false);
  });
});

describe('New and Updated reserved filters', () => {
  it('write relative days, resolved when the search runs', () => {
    expect(reservedTag('New')).toMatchObject({ field: 'posted', value: 'today' });
    expect(reservedTag('Updated')).toMatchObject({ field: 'updated', value: '>=yesterday' });
  });
  it('read as picked whatever day their term was written', () => {
    const base = { tags: [], confidences: [], confidenceBands: [] };
    expect(reservedPicked({ ...base, postedDays: ['today'] })).toEqual(['New']);
    expect(reservedPicked({ ...base, updatedBounds: [{ op: '>=', day: 'yesterday' }] })).toEqual(['Updated']);
    expect(reservedPicked(base)).toEqual([]);
  });
});

describe('merged tag spellings', () => {
  it('saves an old spelling as the one that was kept', () => {
    expect(cleanTag('Data Centre')).toBe('Data Centers');
    expect(uniqueTags(['DataCenter', 'Data Centres', 'UnitedStates'])).toEqual(['Data Centers', 'United States']);
    expect(cleanTag('AI Data Center Legislation')).toBe('AI Data Center Legislation');
    expect(uniqueTags(['Spinoff', 'Spin-Off', 'Spin-off'])).toEqual(['Spin-off']);
  });

  it('moves an old tag URL, never the kept one', () => {
    expect(movedTagSlug('data-center')).toBe('data-centers');
    expect(movedTagSlug('unitedstates')).toBe('united-states');
    expect(movedTagSlug('spinoff')).toBe('spin-off');
    expect(movedTagSlug('spin-off')).toBeNull();
    expect(movedTagSlug('data-centers')).toBeNull();
    expect(movedTagSlug('anime')).toBeNull();
  });
});
