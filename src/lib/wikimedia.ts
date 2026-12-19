// Wikimedia serves a few widths ready-made (120, 250, 330, 500...); another
// width is rendered on request, which is slow and rate limited.
export function thumb(url: string | null, width = 120): string | null {
  if (!url) return null;
  return url.includes('Special:FilePath/') ? url.replace(/([?&])width=\d+/, `$1width=${width}`) : url;
}
