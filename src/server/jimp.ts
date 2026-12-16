// The Jimp the app decodes and encodes with: Jimp 2, set up to give the pixels
// and bytes Jimp 1 gave, so that pictures and fingerprints made now still
// match the ones already stored (imageHash.ts).
import { createJimp } from '@jimp/core';
import { BitmapImage, GifCodec, GifFrame, GifUtil } from 'gifwrap';
import { defaultFormats, defaultPlugins } from 'jimp';
import jpegJs, { type BufferRet } from 'jpeg-js';
import omggif from 'omggif';
import { PNG } from 'pngjs';
import Resize from './jimp1Resize.js';

type Bitmap = { width: number; height: number; data: Buffer };
type DecodeOptions = { maxMemoryUsageInMB?: number; maxResolutionInMP?: number };

// Jimp 1's flattening for formats without alpha, onto a transparent background:
// colour stays (after the same float round trip) and fully transparent pixels
// turn black. JPEG and GIF say they have alpha so that Jimp 2 leaves them to it.
function flatten({ width, height, data }: Bitmap): Bitmap {
  const out = Buffer.from(data);
  for (let i = 0; i < out.length; i += 4) {
    const alpha = data[i + 3] / 255;
    for (let c = i; c < i + 3; c++) out[c] = (((data[c] / 255) * alpha) / alpha) * 255;
  }
  return { width, height, data: out };
}

// Jimp 1's codecs, on the libraries it used. Jimp 2 has its own: its JPEG
// decoder smooths colour differently, so nearly every photo comes out with
// slightly different pixels, and its PNG and GIF writers pick other encodings.
const jpeg = () => ({
  mime: 'image/jpeg' as const,
  hasAlpha: true,
  encode: (bitmap: Bitmap, { quality = 100 }: { quality?: number } = {}): Buffer => (jpegJs.encode(flatten(bitmap), quality) as BufferRet).data,
  decode: (data: Buffer, options?: DecodeOptions): Bitmap => jpegJs.decode(data, options),
});

const png = () => ({
  mime: 'image/png' as const,
  hasAlpha: true,
  // Filter -1 (chosen per row), deflate strategy 3, always RGBA.
  encode: (bitmap: Bitmap): Buffer => {
    const image = new PNG({ width: bitmap.width, height: bitmap.height });
    image.data = bitmap.data;
    return PNG.sync.write(image, { deflateLevel: 9, deflateStrategy: 3, filterType: -1, colorType: 6, inputHasAlpha: true });
  },
  decode: (data: Buffer): Bitmap => {
    const { width, height, data: pixels } = PNG.sync.read(data);
    return { width, height, data: pixels };
  },
});

// The first frame only, as before.
const gif = () => ({
  mime: 'image/gif' as const,
  hasAlpha: true,
  encode: async (input: Bitmap): Promise<Buffer> => {
    const bitmap = flatten(input);
    const image = new BitmapImage(bitmap);
    GifUtil.quantizeDekker(image, 256);
    return (await new GifCodec().encodeGif([new GifFrame(bitmap)], {})).buffer;
  },
  decode: (data: Buffer): Bitmap => {
    const reader = new omggif.GifReader(data);
    const pixels = Buffer.alloc(reader.width * reader.height * 4);
    reader.decodeAndBlitFrameRGBA(0, pixels);
    return { width: reader.width, height: reader.height, data: pixels };
  },
});

const replaced = [jpeg, png, gif];
const mimes: string[] = replaced.map((format) => format().mime);

const Base = createJimp({
  formats: [...defaultFormats.filter((format) => !mimes.includes(format().mime)), ...replaced],
  plugins: defaultPlugins,
});

// Reads a picture as Jimp 1 did: without its colour profile, which Jimp 2
// would otherwise write into the output.
export async function decodeImage(input: Buffer, options?: { 'image/jpeg'?: DecodeOptions }) {
  const image = await Base.fromBuffer(input, options);
  image.iccProfile = undefined;
  return image;
}

export const Jimp = Base;

type Resizable = { bitmap: Bitmap; crop(options: { x: number; y: number; w: number; h: number }): unknown };

// Jimp 1's resize, in place; the height follows the width unless given.
export function resizeImage(image: { bitmap: { width: number; height: number; data: Uint8Array } }, w: number, h = image.bitmap.height * (w / image.bitmap.width)) {
  const { bitmap } = image;
  const width = Math.round(w) || 1;
  const height = Math.round(h) || 1;
  new Resize(bitmap.width, bitmap.height, width, height, true, true, (buffer) => {
    bitmap.data = Buffer.from(buffer);
    bitmap.width = width;
    bitmap.height = height;
  }).resize(bitmap.data);
}

// Jimp 1's cover to a square, in place: scale to fill, then crop the centre.
export function coverSquare(image: object, size: number) {
  const target = image as Resizable;
  const { width, height } = target.bitmap;
  const factor = size / Math.min(width, height);
  resizeImage(target, width * factor, height * factor);
  target.crop({ x: (target.bitmap.width - size) / 2, y: (target.bitmap.height - size) / 2, w: size, h: size });
}
