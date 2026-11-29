// Contact sheets of the gathered competitor pictures, as the tiles the site
// would show, to look at before upload. Numbers are positions in
// <dir>/sheets/index.json.
//
//   npx tsx scripts/products/competitorPicturesSheets.ts <dir> [--only <keys.json>]

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import sharp, { type OverlayOptions } from 'sharp';
import { competitorTile } from '@/server/competitorTile';
import type { Found } from './competitorPicturesGather.types';

const dir = path.resolve(process.argv[2]);
const only = process.argv[3] === '--only' ? new Set<string>(JSON.parse(readFileSync(process.argv[4], 'utf8'))) : null;
const found: Record<string, Found> = JSON.parse(readFileSync(path.join(dir, 'found.json'), 'utf8'));
const out = path.join(dir, 'sheets');
mkdirSync(out, { recursive: true });
const indexFile = path.join(out, 'index.json');
const index: string[] = existsSync(indexFile) ? JSON.parse(readFileSync(indexFile, 'utf8')) : [];

const COLS = 5;
const ROWS = 6;
const W = 320;
const H = 216 + 50;
const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const cut = (s: string, n: number) => (s.length > n ? `${s.slice(0, n - 1)}…` : s);

async function run() {
  const keys = Object.keys(found)
    .filter((k) => found[k].file && (!only || only.has(k)))
    .sort();
  for (const k of keys) if (!index.includes(k)) index.push(k);
  const prefix = only ? 'redo' : 'sheet';
  let n = 0;
  for (let at = 0; at < keys.length; at += COLS * ROWS) {
    const parts: OverlayOptions[] = [];
    for (const [i, key] of keys.slice(at, at + COLS * ROWS).entries()) {
      const f = found[key];
      const left = (i % COLS) * (W + 8);
      const top = Math.floor(i / COLS) * (H + 8);
      try {
        parts.push({ input: await competitorTile(readFileSync(path.join(dir, f.file!)), f.whole), left, top });
      } catch (err) {
        console.log(`${key}: ${(err as Error).message}`);
      }
      const label = `<svg width="${W}" height="50" xmlns="http://www.w3.org/2000/svg"><rect width="100%" height="100%" fill="#111"/>
        <text x="4" y="20" font-family="Helvetica" font-size="17" font-weight="bold" fill="#fff">${index.indexOf(key)} ${esc(cut(f.name, 32))}</text>
        <text x="4" y="41" font-family="Helvetica" font-size="13" fill="#9cf">${esc(cut(f.title ?? '', 48))}</text></svg>`;
      parts.push({ input: Buffer.from(label), left, top: top + 216 });
    }
    const file = path.join(out, `${prefix}-${String(++n).padStart(2, '0')}.jpg`);
    await sharp({ create: { width: COLS * (W + 8), height: ROWS * (H + 8), channels: 3, background: '#d33' } })
      .composite(parts)
      .jpeg({ quality: 82 })
      .toFile(file);
  }
  writeFileSync(indexFile, JSON.stringify(index));
  console.log(`${keys.length} tiles on ${n} sheets in ${out}`);
}
run();
