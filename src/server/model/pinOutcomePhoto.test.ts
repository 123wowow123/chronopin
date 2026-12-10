import { describe, expect, it, vi } from 'vitest';
vi.mock('../db', () => ({ default: {} }));
import { outcomeKey } from './pinOutcomePhoto';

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
