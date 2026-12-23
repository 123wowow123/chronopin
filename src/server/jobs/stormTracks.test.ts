import { describe, expect, it } from 'vitest';
import { stormFrames, type EonetEvent } from './stormTracks';

describe('stormFrames', () => {
  // Suomi NPP has answered with all-black frames since November 2026.
  it('asks Worldview for the NOAA-20 layer', () => {
    const e = {
      geometry: [{ magnitudeValue: 65, date: '2026-12-22T00:00:00Z', coordinates: [-147, -10.3] }],
    } as unknown as EonetEvent;
    expect(stormFrames(e)[0].originalUrl).toContain('LAYERS=VIIRS_NOAA20_CorrectedReflectance_TrueColor&');
  });
});
