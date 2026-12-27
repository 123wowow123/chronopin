import { expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { createTranslator } from '@/lib/i18n/translate';
import en from '@/lib/i18n/messages/en';
import { componentModels } from '@/lib/componentPrices';
import { ComponentPrices } from './ComponentPrices';

it('keeps variants distinct and deduplicates repeated models', () => {
  expect(componentModels('RTX5070Ti vs RX 9070 XT vs RTX 5070 Ti')).toEqual(['RTX 5070 Ti', 'RX 9070 XT']);
  expect(componentModels('RTX 5060 Ti 16 GB')).toEqual(['RTX 5060 Ti 16GB']);
  expect(componentModels('RX 9060 XT')).toEqual(['RX 9060 XT 8GB', 'RX 9060 XT 16GB']);
});
it.each(['RTX 5090 Laptop', 'RX 9070 GRE', 'RTX 5070 Super', 'GPU rental RTX 5090', 'Weather'])('omits %s', title => {
  expect(renderToStaticMarkup(<ComponentPrices title={title} t={createTranslator(en, 'en')} />)).toBe('');
});
it('renders dated, sourced US prices and the period change', () => {
  const html = renderToStaticMarkup(<ComponentPrices title="RTX 5070" t={createTranslator(en, 'en')} />);
  for (const label of ['Jul', 'Oct', '2026', '$600', '$900', '+50%', 'TechSpot Q3', 'TechSpot Q4']) expect(html).toContain(label);
});

it.each([
  ['Intel 14th Gen', 'Core i9-14900K', 'CPU · Core i9-14900K', '$349.99', 'cpu.live'],
  ['Intel Arrow Lake', 'Core Ultra 9 285K', 'CPU · Core Ultra 9 285K', '$379.99', 'cpu.live'],
  ['DDR4 support', '', 'RAM · DDR4 · 32 GB', '$249.99', 'rams.live'],
  ['Alder Lake', 'DDR5 and PCIe', 'RAM · DDR5 · 32 GB', '$577.99', 'rams.live'],
  ['NAND deal', 'SSD business', 'SSD · NVMe · 2 TB', '$359.99', 'ssd.live'],
])('renders %s with dates and source', (title, description, model, price, host) => {
  const html = renderToStaticMarkup(<ComponentPrices title={title} description={description} t={createTranslator(en, 'en')} />);
  for (const label of [model, price, host, 'Oct 1', 'Dec 26', 'component-prices']) expect(html).toContain(label);
});
it.each(['Ram 1500', 'LPDDR5X', 'GDDR5', 'solid-state battery', 'i9-14900KF', '512GB NVMe SSD', '8GB DDR4'])('skips %s', title => {
  expect(componentModels(title)).toEqual([]);
});

it('keeps monthly GPU history and shows a new dated price with both sources', () => {
  const history = [{ label: 'RTX 5070', points: [{ x: '2027-01-02', value: 849.99 }] }];
  const html = renderToStaticMarkup(<ComponentPrices title="RTX 5070" history={history} t={createTranslator(en, 'en')} />);
  for (const label of ['TechSpot', 'rtx.live', 'Jan 2', '2026–2027', '$849.99', '$900']) expect(html).toContain(label);
  expect(html).not.toContain('$600');
});
