// Finds a picture for each competing product that has no rival pin to borrow one
// from (CompetitorPicture, 0275). For every name in the input rows it searches
// image results, ranks the ones whose title or address names the product, and
// downloads the first that decodes. Nothing is published here: look at the
// sheets competitorPicturesSheets.ts makes, then upload what passed.
//
//   npx tsx scripts/products/competitorPicturesGather.ts <dir> [--skip N]
//
// <dir>/rows.json   [{ name, maker, ... }] (the PinCompetitor rows wanting one)
// <dir>/found.json  written: { key: { name, maker, pick, source, page, title, file, candidates } }
// Re-running only looks up names with no pick. <dir>/reject.json
// ({ key: [imageUrl, ...] }) drops pictures that failed the look and picks the
// next candidate; a { key: { q } } entry also searches again with that query.

import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import sharp from 'sharp';
import type { Candidate, Found } from './competitorPicturesGather.types';

const dir = path.resolve(process.argv[2] ?? '.scrape/prod-batches/competitor-pictures');
const UA = 'Mozilla/5.0 (compatible; Chronopin/1.0)';

// `q` is a hand-written search, whose results are taken in the order the search
// gave them; `whole` shows the picture uncut.
// A result whose title holds `not` (a sibling model's words) is passed over.
// `need` and `skip` are patterns (any case) a result's title or addresses must
// and must not hold: the model year of the generation meant, a sibling's name.
type Reject = { urls?: string[]; q?: string; whole?: boolean; not?: string; need?: string; skip?: string };

const read = <T>(file: string, fallback: T): T => (existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : fallback);
const rows = read<{ name: string; maker: string | null }[]>(path.join(dir, 'rows.json'), []);
const found = read<Record<string, Found>>(path.join(dir, 'found.json'), {});
const reject = read<Record<string, Reject>>(path.join(dir, 'reject.json'), {});
mkdirSync(path.join(dir, 'images'), { recursive: true });

const fold = (s: string) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();
const words = (s: string) => fold(s).split(/[^\p{L}\p{N}+]+/u).filter((w) => w && !['the', 'a', 'an', 'of', 'and', 'with'].includes(w));

const BAD_HOST = /(shutterstock|alamy|istockphoto|gettyimages|dreamstime|123rf|depositphotos|pinterest|pinimg|tiktok|fbsbx|facebook|instagram|ytimg|youtube|redd\.it|redditmedia)/i;
const ACCESSORY = /\b(case|cover|charger|strap|protector|skin|cable|accessor\w*|replacement|wallpaper|toy|lego|diecast|manual|poster)\b/i;

function score(c: { image: string; page: string; title: string }, name: string, maker: string | null, order: number): number {
  // A name's bracketed note ("Super Mario Strikers") need not be in the title.
  const core = words(name.replace(/\([^)]*\)/g, ' '));
  const hay = fold(`${c.title} ${decodeSafe(c.page)} ${decodeSafe(c.image)}`);
  const squeezed = hay.replace(/[^\p{L}\p{N}+]+/gu, '');
  const has = (w: string) => (w.length < 3 ? new RegExp(`(^|[^a-z0-9])${w.replace('+', '\\+')}([^a-z0-9]|$)`).test(hay) : squeezed.includes(w));
  const makerWords = maker ? words(maker) : [];
  // The maker's words are often left off a title ("AirGo A5"), so they count less.
  const own = core.filter((w) => !makerWords.includes(w));
  const wanted = own.length ? own : core;
  const share = wanted.filter(has).length / (wanted.length || 1);
  let s = share * 10;
  if (share < 1) s -= 4;
  if (squeezed.includes(core.join(''))) s += 2;
  if (words(c.title).join(' ').includes(core.join(' '))) s += 1;
  const host = hostOf(c.page);
  if (makerWords.some((w) => w.length > 2 && host.includes(w))) s += 2;
  if (host.endsWith('wikipedia.org')) s += 1;
  if (BAD_HOST.test(c.image) || BAD_HOST.test(host)) s -= 20;
  if (/\bvs\.?\b|versus|alternative|comparison|\bbest\b|\btop \d/i.test(c.title)) s -= 3;
  if (ACCESSORY.test(c.title) && !ACCESSORY.test(name)) s -= 3;
  return s - order * 0.12;
}

function decodeSafe(url: string) {
  try {
    return decodeURIComponent(url);
  } catch {
    return url;
  }
}
function hostOf(url: string) {
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return '';
  }
}
const unescape = (s: string) => s.replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');

async function search(query: string, name: string, maker: string | null, inOrder = false): Promise<Candidate[]> {
  const url = `https://www.bing.com/images/search?${new URLSearchParams({ q: query, form: 'HDRSC2', first: '1' })}`;
  const res = await fetch(url, { headers: { 'User-Agent': UA, 'Accept-Language': 'en-US,en;q=0.8' }, signal: AbortSignal.timeout(25_000) });
  if (!res.ok) throw new Error(`search ${res.status}`);
  const html = await res.text();
  const out: Candidate[] = [];
  for (const m of html.matchAll(/ m="(\{[^"]+\})"/g)) {
    try {
      const d = JSON.parse(unescape(m[1])) as { murl?: string; purl?: string; t?: string };
      if (!d.murl || !d.purl) continue;
      const c = { image: d.murl, page: d.purl, title: d.t ?? '' };
      out.push({ ...c, score: score(c, name, maker, out.length) });
    } catch {
      // a tile with no readable metadata
    }
  }
  if (inOrder) return out.filter((c) => !BAD_HOST.test(c.image) && !BAD_HOST.test(hostOf(c.page))).slice(0, 35);
  return out.sort((a, b) => b.score - a.score).slice(0, 12);
}

async function download(c: Candidate, key: string): Promise<string | null> {
  try {
    const res = await fetch(c.image, { headers: { 'User-Agent': UA, Accept: 'image/jpeg,image/png,image/webp,*/*;q=0.5' }, signal: AbortSignal.timeout(20_000) });
    if (!res.ok || Number(res.headers.get('content-length') ?? 0) > 15_000_000) return null;
    const data = Buffer.from(await res.arrayBuffer());
    if (data.length > 15_000_000) return null;
    const meta = await sharp(data).metadata();
    if (!meta.width || !meta.height || meta.format === 'svg') return null;
    const ratio = meta.width / meta.height;
    if (meta.width < 240 || meta.height < 150 || ratio > 3.6 || ratio < 0.4) return null;
    // Named for the product and the picture, so an earlier pick is never overwritten.
    const file = `images/${createHash('sha256').update(`${key}\n${c.image}`).digest('hex').slice(0, 16)}.bin`;
    writeFileSync(path.join(dir, file), data);
    return file;
  } catch {
    return null;
  }
}

const keyOf = (name: string) => name.trim().toLowerCase();

async function one(key: string, name: string, maker: string | null) {
  const out = reject[key];
  const dropped = new Set(out?.urls ?? []);
  let entry = found[key];
  if (out?.whole && entry) entry.whole = true;
  if (entry?.file && !dropped.has(entry.source!) && (!out?.q || entry.q === out.q)) return false;
  const withMaker = maker && !words(maker).some((w) => words(name).includes(w)) ? `${maker.split(/[/(]/)[0].trim()} ${name}` : name;
  if (!entry || !entry.candidates.length || (out?.q && entry.q !== out.q)) {
    const candidates = await search(out?.q ?? withMaker, name, maker, !!out?.q);
    entry = { name, maker, candidates, ...(out?.q ? { q: out.q } : {}) };
  }
  delete entry.file;
  delete entry.source;
  delete entry.page;
  delete entry.title;
  for (const c of entry.candidates) {
    if (dropped.has(c.image) || (!out?.q && c.score < 5) || (out?.not && c.title.includes(out.not))) continue;
    const about = `${c.title} ${decodeSafe(c.page)}`;
    if (out?.need && !new RegExp(out.need, 'i').test(`${about} ${decodeSafe(c.image)}`)) continue;
    if (out?.skip && new RegExp(out.skip, 'i').test(c.title)) continue;
    const file = await download(c, key);
    if (!file) continue;
    Object.assign(entry, { file, source: c.image, page: c.page, title: c.title });
    break;
  }
  found[key] = entry;
  return true;
}

async function run() {
  const names = new Map<string, { name: string; maker: string | null }>();
  for (const r of rows) if (!names.has(keyOf(r.name))) names.set(keyOf(r.name), r);
  const queue = [...names];
  let done = 0;
  let worked = 0;
  const errors: string[] = [];
  const save = () => writeFileSync(path.join(dir, 'found.json'), JSON.stringify(found, null, 1));
  await Promise.all(
    Array.from({ length: 4 }, async () => {
      for (let next = queue.shift(); next; next = queue.shift()) {
        const [key, r] = next;
        try {
          if (await one(key, r.name.trim(), r.maker)) {
            worked++;
            await new Promise((resolve) => setTimeout(resolve, 700));
          }
        } catch (err) {
          errors.push(`${r.name}: ${(err as Error).message}`);
        }
        if (++done % 50 === 0) {
          save();
          console.log(`${done}/${names.size}`);
        }
      }
    }),
  );
  save();
  const have = [...names.keys()].filter((k) => found[k]?.file).length;
  console.log(`${names.size} names, ${worked} looked up, ${have} with a picture, ${errors.length} errors`);
  for (const e of errors.slice(0, 30)) console.log(e);
}
run();
