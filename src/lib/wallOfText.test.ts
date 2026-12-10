import { describe, expect, it } from 'vitest';
import { wallOfText } from './wallOfText';

const long = `<li>${'Polymarket priced it at 10%. '.repeat(20)}</li>`;

describe('wallOfText', () => {
  it('refuses an appended long bullet, and loose text with no tags', () => {
    expect(wallOfText('<ul><li>Short.</li></ul>', `<ul>${long}<li>Short.</li></ul>`)).toMatch(/Wall of text/);
    expect(wallOfText('', 'word '.repeat(120))).toMatch(/Wall of text/);
  });

  it('allows short blocks, long tables and edits that make an old wall no worse', () => {
    const table = `<table><tbody>${'<tr><td>December 8</td><td>10%</td></tr>'.repeat(30)}</tbody></table>`;
    expect(wallOfText('', `<p>Lead.</p>${table}`)).toBeNull();
    expect(wallOfText(`<ul>${long}</ul>`, `<ul>${long}<li>Short.</li></ul>`)).toBeNull();
  });

  it('refuses growth past the total cap', () => {
    const many = (n: number) => `<ul>${'<li>Polymarket priced it at 10% on that day, thinly traded.</li>'.repeat(n)}</ul>`;
    expect(wallOfText(many(50), many(70))).toMatch(/over 3000/);
  });
});
