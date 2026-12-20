import { NextRequest, NextResponse } from 'next/server';
import {
  SEED_MUSIC_RANKINGS,
  getLandingPageOrderedRankings,
  getMusicRankingEntry,
  stripMusicAlbumTracks,
} from '@/lib/music';

export async function GET(request: NextRequest) {
  const albumId = request.nextUrl.searchParams.get('albumId');
  if (albumId) {
    const entry = getMusicRankingEntry(albumId);
    return NextResponse.json(
      { tracks: entry?.album?.tracks ?? [] },
      { headers: { 'Cache-Control': 'public, max-age=3600, stale-while-revalidate=86400' } },
    );
  }

  const playlist = stripMusicAlbumTracks(getLandingPageOrderedRankings(SEED_MUSIC_RANKINGS));
  return NextResponse.json(
    { playlist },
    { headers: { 'Cache-Control': 'public, max-age=3600, stale-while-revalidate=86400' } },
  );
}
