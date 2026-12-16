import jpegJs from 'jpeg-js';
import sharp from 'sharp';
import { describe, expect, it } from 'vitest';
import { decodeImage } from './jimp';

// Stored pictures and fingerprints were made with Jimp 1's pixels.
describe('decodeImage', () => {
  const picture = () => sharp({ create: { width: 33, height: 17, channels: 3, noise: { type: 'gaussian', mean: 128, sigma: 60 }, background: '#000000' } });

  it('decodes a JPEG as jpeg-js does', async () => {
    const jpeg = await picture().jpeg().toBuffer();
    expect((await decodeImage(jpeg)).bitmap.data.equals(jpegJs.decode(jpeg).data)).toBe(true);
  });

  it('drops the colour profile, so none is written back', async () => {
    const jpeg = await picture().withIccProfile('p3').jpeg().toBuffer();
    const out = await (await decodeImage(jpeg)).getBuffer('image/jpeg');
    expect((await sharp(out).metadata()).icc).toBeUndefined();
  });
});
