import { plainText } from './format';

// TechSpot's lowest available US desktop card by model, in USD.
// July and August are from Q3, September and October from Q4.
export const sources = [
  'https://www.techspot.com/article/3167-gpu-pricing-q3-2026/',
  'https://www.techspot.com/article/3192-gpu-pricing-q4-2026/',
];
export const months = ['2026-07', '2026-08', '2026-09', '2026-10'] as const;
const prices: Record<string, [number, number, number, number]> = {
  'RTX 5050': [290, 300, 310, 420],
  'RTX 5060': [340, 450, 450, 450],
  'RTX 5060 Ti 8GB': [360, 500, 500, 530],
  'RTX 5060 Ti 16GB': [570, 730, 780, 790],
  'RTX 5070': [600, 800, 840, 900],
  'RTX 5070 Ti': [960, 1050, 1120, 1250],
  'RTX 5080': [1250, 1550, 1580, 2200],
  'RTX 5090': [3980, 4900, 6890, 9400],
  'RX 9060 XT 8GB': [360, 360, 450, 500],
  'RX 9060 XT 16GB': [450, 460, 500, 620],
  'RX 9070': [620, 630, 650, 700],
  'RX 9070 XT': [690, 750, 790, 870],
};

function gpuModels(title: string) {
  if (/\b(laptops?|notebooks?|mobile|rentals?|renting|cloud|per hour)\b/i.test(title)) return [];
  const models = new Set<string>();
  for (const match of title.matchAll(/\b(RTX|RX)[ -]?(\d{4})(?:\s*(Ti|XT|GRE|SUPER|D))?\b(?:\s*\(?(\d+)\s*GB\b)?/gi)) {
    const [, family, number, suffix, size] = match;
    const variant = suffix?.toLowerCase() === 'ti' ? 'Ti' : suffix?.toUpperCase();
    const name = [family.toUpperCase(), number, variant].filter(Boolean).join(' ');
    for (const key of Object.keys(prices)) {
      if (key === name || (size ? key === name + ' ' + size + 'GB' : key.startsWith(name + ' ') && /\dGB$/.test(key))) {
        models.add(key);
      }
    }
  }
  return [...models];
}


// Store lows for exact processors, in-stock medians for memory and storage.
// The latter track the inventory available on each date, not a fixed basket.
export const dates = ['2026-10-01', '2026-11-01', '2026-12-01', '2026-12-26'] as const;
type Series = [number, number, number, number];
const cpus: [RegExp, string, Series][] = [
  [/\bi9[ -]14900K\b/i, 'Core i9-14900K', [439.99, 429.99, 339.99, 349.99]],
  [/\bi7[ -]14700K\b/i, 'Core i7-14700K', [359.99, 389.99, 299, 269.99]],
  [/\bUltra 9 285K\b/i, 'Core Ultra 9 285K', [499.99, 479.99, 379.99, 379.99]],
  [/\bUltra 7 270K Plus\b/i, 'Core Ultra 7 270K Plus', [299.99, 299.99, 249.99, 269.99]],
  [/\b5800X3D\b/i, 'Ryzen 7 5800X3D', [319.99, 319.99, 279.99, 299.99]],
];
const memory: Record<string, Record<number, Series>> = {
  DDR4: {16: [143.99,154.99,140.99,134.99], 32: [260.99,263.49,249.99,249.99], 64: [714.99,664.99,454.99,427.60]},
  DDR5: {16: [267.99,289.99,294.99,292.49], 32: [549.99,569.99,587.49,577.99], 48: [739.99,826.99,914.99,999.99],
    64: [1180,1293,1360,1319], 96: [1550,1550,2100,2450], 128: [3500,3900,3500,3146]},
};
const nvme: Record<number, Series> = {
  1: [197.50,199.99,199.99,199.99], 2: [336.99,374.99,379.99,359.99],
  4: [649.99,719.76,699.99,719.99], 8: [2100,1920,1920,2025],
};
export type Trend = { kind: 'GPU' | 'CPU' | 'RAM' | 'SSD'; name: string; values: Series };

export function componentTrends(title: string, description = '') {
  const trends: Trend[] = gpuModels(title).map(name => ({ kind: 'GPU', name, values: prices[name] }));
  const text = title + ' ' + plainText(description);
  if (/\b(laptops?|notebooks?|mobile|rentals?|cloud|SO-?DIMM|servers?)\b/i.test(title)) return trends;
  for (const [pattern, name, values] of cpus) {
    if (pattern.test(text)) trends.push({ kind: 'CPU', name, values });
  }
  const ram = text.match(/\bDDR[45]\b/i)?.[0].toUpperCase() ??
    (/\bRAM (prices?|kits?|modules?)\b/i.test(title) ? 'DDR5' : null);
  if (ram && !/\b(LPDDR|GDDR|ECC|RDIMM)/i.test(title)) {
    const size = Number(text.match(/\b(\d+)\s*GB\b/i)?.[1] ?? 32);
    const values = memory[ram][size];
    if (values) trends.push({ kind: 'RAM', name: ram + ' · ' + size + ' GB', values });
  }
  if (/\b(SSDs?|NVMe|solid[- ]state drives?)\b/i.test(text) && !/\b(portable|external|enterprise|USB)\b/i.test(title)) {
    const sata = /\bSATA\b/i.test(text);
    const size = Number(text.match(/\b(\d+)\s*TB\b/i)?.[1] ?? 2);
    const values: Series | undefined = sata ? (size === 2 ? [299.99,349.99,324.99,354.99] : undefined) : nvme[size];
    if (values && !/\b\d+\s*GB\s+(NVMe |SATA )?SSD/i.test(text))
      trends.push({ kind: 'SSD', name: (sata ? 'SATA' : 'NVMe') + ' · ' + size + ' TB', values });
  }
  return trends;
}
export const componentModels = (title: string) => componentTrends(title).map(t => t.name);

// Each provider publishes a dated history table. Its product list can rotate.
export const feeds = {
  cpu: { host: 'cpu.live', title: 'Desktop CPUs', names: cpus.map(([, name]) => name) },
  rtx: { host: 'rtx.live', title: 'GeForce GPUs', names: Object.keys(prices).filter(n => n.startsWith('RTX')) },
  radeon: { host: 'vga.live', title: 'Radeon GPUs', names: Object.keys(prices).filter(n => n.startsWith('RX')) },
  ram: { host: 'rams.live', title: 'Desktop memory kits', names: Object.entries(memory).flatMap(([ddr, sizes]) =>
    Object.keys(sizes).map(size => ddr + ' · ' + size + ' GB')) },
  ssd: { host: 'ssd.live', title: 'Internal SSDs', names: [...Object.keys(nvme).map(size => 'NVMe · ' + size + ' TB'), 'SATA · 2 TB'] },
};
export type Feed = keyof typeof feeds;
export const feedKeys = Object.keys(feeds) as Feed[];
export const retailSlug = (key: Feed) => 'pc-retail-' + key;
export const trendUrl = (key: Feed) => 'https://' + feeds[key].host + '/price-trends';
export function productUrl(key: Feed, name: string) {
  const path = key === 'cpu' ? 'processors/' : key === 'rtx' ? 'gpus/geforce-' : 'gpus/radeon-';
  return 'https://' + feeds[key].host + '/' + path + name.toLowerCase().replaceAll(' ', '-');
}
