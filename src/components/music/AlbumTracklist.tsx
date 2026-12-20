'use client';

import { useEffect, useState } from 'react';
import type { MusicAlbumTrack, MusicRankingEntry } from '@/lib/musicClient';
import { useMusicPlayer } from './MusicPlayerContext';
import { useT } from '@/lib/client/i18n';
import type { MessageKey } from '@/lib/i18n/translate';

// Plays an album track as a regular queue entry so the global player bar, next/previous and
// the 30s progress all work unchanged. The `~t<n>` suffix is stripped for "locate on page".
export function albumTrackEntry(
  song: MusicRankingEntry,
  n: number,
  tracksOverride?: MusicAlbumTrack[],
): MusicRankingEntry | undefined {
  const tracks = tracksOverride ?? song.album?.tracks;
  const t = tracks?.find((x) => x.n === n);
  if (!t) return undefined;
  return {
    ...song,
    id: `${song.id}~t${n}`,
    title: t.title,
    artist: t.artist ?? song.artist,
    audioUrl: t.previewUrl,
    youtubeId: undefined,
    youtubeUrl: undefined,
    artworkUrl: song.album?.artworkUrl || song.artworkUrl,
  };
}

const norm = (s: string) => s.toLowerCase().replace(/\(.*?\)|\[.*?\]/g, '').replace(/[^\p{L}\p{N}]+/gu, '');

export function AlbumTracklist({
  song,
  open: initiallyOpen = false,
  scroll = true,
  label,
}: {
  song: MusicRankingEntry;
  pinHref?: string;
  queue?: MusicRankingEntry[];
  open?: boolean;
  scroll?: boolean;
  /** Replaces the "Album" / "EP" / "Single" kind label. */
  label?: string;
}) {
  const album = song.album;
  const [open, setOpen] = useState(initiallyOpen);
  const [lazyTracks, setLazyTracks] = useState<MusicAlbumTrack[] | null>(null);
  const t = useT();
  const gm = (key: string, values?: Record<string, string | number>) => t(`guides.music.${key}` as MessageKey, values);
  const { currentTrack, isPlaying, togglePlay } = useMusicPlayer();

  const tracks = album?.tracks.length ? album.tracks : (lazyTracks ?? []);
  const trackCount = tracks.length || album?.trackCount || 0;

  useEffect(() => {
    if (!open || !album || album.tracks.length > 0 || lazyTracks !== null || trackCount === 0) return;
    let cancelled = false;
    void fetch(`/api/music/playlist?albumId=${encodeURIComponent(song.id)}`)
      .then((res) => (res.ok ? res.json() : { tracks: [] }))
      .then((data: { tracks?: MusicAlbumTrack[] }) => {
        if (!cancelled) setLazyTracks(Array.isArray(data.tracks) ? data.tracks : []);
      })
      .catch(() => {
        if (!cancelled) setLazyTracks([]);
      });
    return () => {
      cancelled = true;
    };
  }, [open, album, lazyTracks, trackCount, song.id]);

  if (!album || trackCount === 0) return null;

  const queue = tracks.map((tr) => albumTrackEntry(song, tr.n, tracks)!).filter(Boolean);
  const kind = label ?? (album.kind === 'album' ? gm('kindAlbum') : album.kind === 'ep' ? gm('kindEp') : gm('kindSingle'));

  return (
    <div className={`${scroll ? 'mb-2 border-[var(--rule)]/60 bg-[var(--paper)]/80' : 'border-line bg-raised/40'} rounded-lg border text-xs`}>
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        className="flex w-full cursor-pointer items-center justify-between gap-2 px-2.5 py-1.5 text-left"
      >
        <span className="min-w-0">
          <span className="text-[10px] font-semibold uppercase tracking-wide text-[var(--soft)]">{kind} · </span>
          <span className="font-semibold text-[var(--text)]">{album.title}</span>
        </span>
        <span className="shrink-0 text-[10px] text-[var(--soft)]">
          {gm('tracks', { count: trackCount })} {open ? '▴' : '▾'}
        </span>
      </button>
      {open ? (
        <ol className={`divide-y border-t ${scroll ? 'divide-[var(--rule)]/50 border-[var(--rule)]/60 max-h-64 overflow-y-auto scroll-thumb overscroll-contain pb-1' : 'divide-line border-line'}`}>
          {tracks.map((tr, i) => {
            const entry = queue[i];
            if (!entry) return null;
            const playing = currentTrack?.id === entry.id && isPlaying;
            const isThis = norm(tr.title) === norm(song.title);
            return (
              <li key={tr.n} className="flex items-center gap-2 px-2.5 py-1.5">
                <button
                  type="button"
                  onClick={() => togglePlay(entry, queue)}
                  aria-label={gm(playing ? 'pausePreviewAria' : 'playPreviewAria', { title: tr.title })}
                  className="flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-full border border-[var(--green,#1f7a4d)]/40 text-[var(--green,#1f7a4d)] transition-colors hover:bg-[var(--green,#1f7a4d)]/10"
                >
                  <svg className="size-3 fill-current" viewBox="0 0 24 24">
                    {playing ? <path d="M6 19h4V5H6v14zm8-14v14h4V5h-4z" /> : <path d="M8 5v14l11-7z" />}
                  </svg>
                </button>
                <span className="w-5 shrink-0 text-right font-mono text-[10px] tabular-nums text-[var(--soft)]">{tr.n}</span>
                <span className={`min-w-0 flex-1 truncate ${isThis ? 'font-semibold text-[var(--green,#1f7a4d)]' : 'text-[var(--text)]'}`}>
                  {tr.title}
                </span>
                <span className="font-mono text-[10px] text-[var(--soft)]">0:30</span>
              </li>
            );
          })}
        </ol>
      ) : null}
    </div>
  );
}
