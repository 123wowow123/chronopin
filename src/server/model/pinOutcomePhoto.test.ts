import { describe, expect, it, vi } from 'vitest';
vi.mock('../db', () => ({ default: {} }));
import sharp from 'sharp';
import { cropPerson, outcomeKey } from './pinOutcomePhoto';

describe('outcomeKey', () => {
  it('matches one name across the exchanges\' spellings', () => {
    expect(outcomeKey('JD Vance')).toBe(outcomeKey('J.D. Vance'));
    expect(outcomeKey(' Rosal\u00eda ')).toBe(outcomeKey('Rosalia'));
  });

  it('keeps decimals and different names apart', () => {
    expect(outcomeKey('Above 2.5')).not.toBe(outcomeKey('Above 25'));
    expect(outcomeKey('Marco Rubio')).not.toBe(outcomeKey('Marc Rubio'));
  });
});

describe('cropPerson', () => {
  it('cuts a tall photo from the top, keeping the head', async () => {
    // White at the top (the head's place), loud red below it.
    const red = await sharp({ create: { width: 200, height: 200, channels: 3, background: '#ff0000' } }).png().toBuffer();
    const tall = await sharp({ create: { width: 200, height: 400, channels: 3, background: '#ffffff' } }).composite([{ input: red, top: 200, left: 0 }]).png().toBuffer();
    const input = sharp(tall);
    const out = await cropPerson(input, await input.metadata());
    const { data } = await sharp(out).raw().toBuffer({ resolveWithObject: true });
    expect(data[1]).toBeGreaterThan(240);
    expect((await sharp(out).metadata()).height).toBe(480);
  });
});
