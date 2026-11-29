// The tile a competing product's picture is stored as: 320x216, the shape of
// the pin page's list thumbnails. A product shot on a plain ground, a box or a
// poster is shown whole; a wide photograph fills the tile.

import sharp, { type OverlayOptions, type Sharp } from 'sharp';

const WIDTH = 320;
const HEIGHT = 216;

// `whole` shows a picture uncut, for a title card whose words a crop would lose.
export async function competitorTile(input: Buffer, whole = false): Promise<Buffer> {
  const flat = await sharp(input, { failOn: 'none' }).rotate().flatten({ background: '#ffffff' }).toBuffer();
  const small = await sharp(flat).resize(64, 64, { fit: 'fill' }).removeAlpha().raw().toBuffer();
  let white = 0;
  let edge = 0;
  for (let y = 0; y < 64; y++) {
    for (let x = 0; x < 64; x++) {
      if (x > 1 && x < 62 && y > 1 && y < 62) continue;
      edge++;
      const i = (y * 64 + x) * 3;
      if (small[i] > 238 && small[i + 1] > 238 && small[i + 2] > 238) white++;
    }
  }
  const out = (image: Sharp) => image.webp({ quality: 84 }).toBuffer();
  if (white / edge > 0.7) {
    // The white margin is trimmed so the product fills the tile.
    const trimmed = await sharp(flat)
      .trim({ background: '#ffffff', threshold: 14 })
      .toBuffer()
      .catch(() => flat);
    const inner = await sharp(trimmed).resize(WIDTH - 20, HEIGHT - 16, { fit: 'contain', background: '#ffffff' }).toBuffer();
    return out(sharp(inner).extend({ top: 8, bottom: 8, left: 10, right: 10, background: '#ffffff' }));
  }
  const { width = 1, height = 1 } = await sharp(flat).metadata();
  const ratio = width / height;
  if (!whole && ratio >= 1.15 && ratio <= 2.2) return out(sharp(flat).resize(WIDTH, HEIGHT, { fit: 'cover' }));
  // Tall or very wide: whole, over a blurred copy of itself.
  const ground = await sharp(flat).resize(WIDTH, HEIGHT, { fit: 'cover' }).blur(14).modulate({ brightness: 0.8 }).toBuffer();
  const front = await sharp(flat).resize(WIDTH, HEIGHT, { fit: 'inside' }).toBuffer();
  return out(sharp(ground).composite([{ input: front, gravity: 'centre' }]));
}
