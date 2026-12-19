'use client';

import dynamic from 'next/dynamic';
import { useMusicPlayer } from './MusicPlayerContext';

const LazyGlobalMusicPlayerBar = dynamic(
  () => import('./GlobalMusicPlayerBar').then((mod) => mod.GlobalMusicPlayerBar),
  { ssr: false },
);

export function GlobalMusicPlayerGate() {
  const { currentTrack } = useMusicPlayer();
  if (!currentTrack) return null;
  return <LazyGlobalMusicPlayerBar />;
}
