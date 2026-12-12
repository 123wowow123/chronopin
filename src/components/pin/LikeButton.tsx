'use client';

import { useRouter } from '@/lib/client/navigation';
import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Icon } from '@/components/ui/Icon';
import { ReactionPicker } from '@/components/ui/ReactionPicker';
import { api } from '@/lib/client/api';
import { COMMENT_REACTIONS, type CommentReactionName } from '@/lib/commentReactions';
import { useCountBump } from '@/lib/client/countBump';
import { onLive } from '@/lib/client/liveFeed';
import { onLikedChange, setLiked, useLiked } from '@/lib/client/liked';
import { savePendingAction, usePendingAction } from '@/lib/client/pendingAction';
import { authHrefHere } from '@/lib/client/returnSpot';
import { useSession } from '@/lib/client/session';
import { useT } from '@/lib/client/i18n';
import type { PinJson } from '@/lib/types';

// How long a press is held before the bar of reactions opens.
const HOLD_MS = 400;
// How long a mouse rests on the button before its tooltip shows.
const TIP_MS = 300;

type Reactions = NonNullable<PinJson['reactions']>;

// The counts after the viewer's reaction goes from one kind (or none) to another.
function moved(reactions: Reactions, from: CommentReactionName | null, to: CommentReactionName | null): Reactions {
  const next = { ...reactions };
  if (from && next[from]) next[from] -= 1;
  if (to) next[to] = (next[to] ?? 0) + 1;
  return next;
}

// React to a pin. A click gives a heart (or takes back whatever was given);
// pressing and holding (or a right click, or the up arrow) opens the bar of
// six. The kinds people have given show as overlapping emoji beside the count,
// which comes back from the server and follows everyone else's live.
// loadForViewer: the pin came from a cached page shared by every visitor, so
// what this viewer gave it is fetched once they are known.
export function LikeButton({
  pin,
  loadForViewer,
}: {
  pin: Pick<PinJson, 'id' | 'hasLike' | 'likeCount' | 'reactions' | 'myReaction'>;
  loadForViewer?: boolean;
}) {
  const router = useRouter();
  const { isLoggedIn, status } = useSession();
  // null: a landing-page card knows no count, so none is shown until an answer
  // from the server (or this viewer's own click) gives one.
  const [count, setCount] = useState<number | null>(pin.likeCount ?? null);
  const [reactions, setReactions] = useState<Reactions>(pin.reactions ?? {});
  const [busy, setBusy] = useState(false);
  const countRef = useCountBump<HTMLSpanElement>(count ?? 0);
  // Set once this viewer reacts here, so an answer already on its way does
  // not put back what they have just changed.
  const acted = useRef(false);
  const t = useT();
  const [chosen, setChosen] = useState<CommentReactionName | null | undefined>(undefined);
  const shared = pin.hasLike === undefined && !loadForViewer;
  const viewers = useLiked(shared ? pin.id : undefined);
  const stated = pin.myReaction ?? (pin.hasLike ? 'love' : null);
  const mine = chosen !== undefined ? chosen : viewers !== undefined ? viewers : stated;

  // Where the bar of reactions floats, or null while it is shut. It is drawn
  // on the body, as cards and tiles clip what overflows them.
  const [at, setAt] = useState<{ top: number; left: number } | null>(null);
  const pickerId = useId();
  const hold = useRef<ReturnType<typeof setTimeout>>(undefined);
  // The rounded tooltip over the button under a mouse, or null while unshown.
  const [tip, setTip] = useState<{ bottom: number; right: number } | null>(null);
  const tipTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const hideTip = useCallback(() => {
    clearTimeout(tipTimer.current);
    setTip(null);
  }, []);
  useEffect(() => () => clearTimeout(tipTimer.current), []);
  useEffect(() => {
    if (!tip) return;
    window.addEventListener('scroll', hideTip, true);
    return () => window.removeEventListener('scroll', hideTip, true);
  }, [tip, hideTip]);
  // The press now ending opened the bar, so its click is not a like.
  const held = useRef(false);

  useEffect(() => {
    if (!loadForViewer || !isLoggedIn) return;
    let cancelled = false;
    api
      .get<PinJson>(`/api/pins/${pin.id}`)
      .then((fresh) => {
        if (cancelled || acted.current) return;
        setChosen(fresh.myReaction ?? null);
        setReactions(fresh.reactions ?? {});
        setCount(fresh.likeCount ?? 0);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [loadForViewer, isLoggedIn, pin.id]);

  // This viewer's reaction made on another card of the same pin.
  useEffect(
    () =>
      onLikedChange((id, value) => {
        if (id !== pin.id) return;
        acted.current = true;
        setChosen(value);
      }),
    [pin.id],
  );

  // Only the counts: a broadcast is someone else's reaction, not this viewer's.
  useEffect(() => {
    const follow = (changed: { id?: number; likeCount?: number; reactions?: Reactions | null }) => {
      if (changed.id !== pin.id || typeof changed.likeCount !== 'number') return;
      setCount(changed.likeCount);
      setReactions(changed.reactions ?? {});
    };
    const stops = ['pin:like', 'pin:unlike'].map((type) => onLive(type, follow));
    return () => stops.forEach((stop) => stop());
  }, [pin.id]);

  const applyPin = useCallback(
    (updated: PinJson) => {
      setCount(updated.likeCount ?? 0);
      setReactions(updated.reactions ?? {});
      setChosen(updated.myReaction ?? null);
      if (pin.id) setLiked(pin.id, updated.myReaction ?? null);
    },
    [pin.id],
  );

  // The like that sent the reader off to log in finishes once they are back.
  const buttonRef = usePendingAction<HTMLButtonElement>(
    { kind: 'like', id: pin.id },
    isLoggedIn,
    useCallback(() => {
      acted.current = true;
      return api.post<PinJson>(`/api/pins/${pin.id}/like`).then(applyPin);
    }, [pin.id, applyPin]),
  );

  async function react(next: CommentReactionName | null) {
    const before = { chosen, reactions, count };
    acted.current = true;
    setBusy(true);
    setChosen(next);
    setReactions(moved(reactions, mine, next));
    if (count !== null) setCount(count + (next ? 1 : 0) - (mine ? 1 : 0));
    try {
      applyPin(next ? await api.post<PinJson>(`/api/pins/${pin.id}/like`, { reaction: next }) : await api.delete<PinJson>(`/api/pins/${pin.id}/like`));
    } catch {
      setChosen(before.chosen);
      setReactions(before.reactions);
      setCount(before.count);
    } finally {
      setBusy(false);
    }
  }

  function toggle() {
    if (held.current) {
      held.current = false;
      return;
    }
    if (at) {
      setAt(null);
      return;
    }
    if (!isLoggedIn) {
      if (status === 'ready') {
        savePendingAction({ kind: 'like', id: pin.id });
        router.push(authHrefHere());
      }
      return;
    }
    if (busy) return;
    void react(mine ? null : 'love');
  }

  function open() {
    const rect = buttonRef.current?.getBoundingClientRect();
    if (!rect || !isLoggedIn || busy) return false;
    // The bar's width (ReactionPicker), kept inside the window; below the
    // button when there is no room above it.
    const width = window.innerWidth >= 640 ? 310 : 262;
    setAt({
      top: rect.top < 80 ? rect.bottom + 72 : rect.top,
      left: Math.max(8, Math.min(rect.right - width, window.innerWidth - width - 8)),
    });
    return true;
  }

  const endHold = () => clearTimeout(hold.current);
  useEffect(() => () => clearTimeout(hold.current), []);

  // While the bar is up: a press elsewhere, Escape or a scroll shuts it, and
  // a finger that held, slid onto an emoji and lifted picks that one.
  useEffect(() => {
    if (!at) return;
    const bar = () => document.getElementById(pickerId);
    const outside = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!bar()?.contains(target) && !buttonRef.current?.contains(target)) setAt(null);
    };
    const lift = (event: PointerEvent) => {
      const under = document.elementFromPoint(event.clientX, event.clientY)?.closest('button');
      if (held.current && under && bar()?.contains(under)) under.click();
    };
    const key = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      setAt(null);
      buttonRef.current?.focus();
    };
    const shut = () => setAt(null);
    document.addEventListener('pointerdown', outside);
    document.addEventListener('pointerup', lift);
    document.addEventListener('keydown', key);
    window.addEventListener('scroll', shut, true);
    window.addEventListener('resize', shut);
    return () => {
      document.removeEventListener('pointerdown', outside);
      document.removeEventListener('pointerup', lift);
      document.removeEventListener('keydown', key);
      window.removeEventListener('scroll', shut, true);
      window.removeEventListener('resize', shut);
    };
  }, [at, pickerId, buttonRef]);

  // Most given first. The viewer's own is always among them, as a cached
  // page's counts can trail it; a count with no breakdown (a card that did not
  // load one) is shown as a heart.
  const given = COMMENT_REACTIONS.filter((r) => (reactions[r.name] ?? 0) > 0 || r.name === mine).sort((a, b) => (reactions[b.name] ?? 0) - (reactions[a.name] ?? 0));
  const shown = given.length ? given : count ? COMMENT_REACTIONS.filter((r) => r.name === 'love') : [];

  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        onClick={toggle}
        onPointerEnter={(event) => {
          if (event.pointerType !== 'mouse') return;
          const button = event.currentTarget;
          tipTimer.current = setTimeout(() => {
            const rect = button.getBoundingClientRect();
            setTip({ bottom: window.innerHeight - rect.top + 6, right: Math.max(8, window.innerWidth - rect.right) });
          }, TIP_MS);
        }}
        onPointerDown={(event) => {
          held.current = false;
          endHold();
          hideTip();
          if (event.button !== 0 || at) return;
          hold.current = setTimeout(() => {
            held.current = open();
          }, HOLD_MS);
        }}
        onPointerUp={endHold}
        onPointerLeave={() => {
          endHold();
          hideTip();
        }}
        onPointerCancel={endHold}
        onContextMenu={(event) => {
          if (!isLoggedIn) return;
          event.preventDefault();
          endHold();
          open();
        }}
        onKeyDown={(event) => {
          held.current = false;
          if (event.key === 'ArrowUp' && open()) event.preventDefault();
        }}
        disabled={busy || status !== 'ready'}
        aria-pressed={!!mine}
        aria-expanded={!!at}
        aria-controls={at ? pickerId : undefined}
        aria-label={`${mine ? t('like.stop') : t('like.start')} (${t('like.count', { count: count ?? 0 })})`}
        className={`inline-flex touch-manipulation items-center gap-1.5 rounded-md px-2 py-1 text-sm tabular-nums cursor-pointer select-none [-webkit-touch-callout:none] transition duration-150 active:scale-95 motion-reduce:transition-none motion-reduce:active:scale-100 ${mine === 'love' ? 'bg-red-500/15 text-danger-soft hover:bg-red-500/25 active:bg-red-500/35' : mine ? 'bg-ink/10 text-ink hover:bg-ink/15 active:bg-ink/20' : 'text-subtle hover:bg-ink/10 hover:text-ink active:bg-ink/20'}`}
      >
        {shown.length ? (
          <span className="isolate flex" aria-hidden>
            {shown.map((r, i) => (
              <span
                key={r.name}
                data-reaction={r.name}
                style={{ zIndex: shown.length - i }}
                className="relative -ms-1.5 text-lg leading-5 first:ms-0"
              >
                {r.emoji}
              </span>
            ))}
          </span>
        ) : (
          <Icon name="heart" className="size-4" />
        )}
        {count === null ? null : (
          <span ref={countRef} className="inline-block">
            {count}
          </span>
        )}
      </button>
      {tip && !at
        ? createPortal(
            // Drawn on the body like the bar; the button's aria-label says it
            // to screen readers.
            <span
              aria-hidden
              dir="ltr"
              data-like-tip
              style={tip}
              className="pointer-events-none fixed z-50 rounded-full border border-line bg-popover px-3 py-1.5 text-sm whitespace-pre text-ink tabular-nums shadow-lg shadow-shade/40"
            >
              {given.length ? given.map((r) => `${r.emoji} ${reactions[r.name] ?? 1}`).join('   ') : mine ? t('like.stop') : t('like.start')}
            </span>,
            document.body,
          )
        : null}
      {at
        ? createPortal(
            // A portal's events still bubble to the card in React's tree.
            <div
              dir="ltr"
              className="fixed z-50 size-0"
              style={at}
              onClick={(event) => event.stopPropagation()}
              onPointerDown={(event) => event.stopPropagation()}
            >
              <ReactionPicker
                id={pickerId}
                mine={mine}
                onPick={(reaction) => {
                  held.current = false;
                  setAt(null);
                  buttonRef.current?.focus({ preventScroll: true });
                  if (!busy) void react(reaction === mine ? null : reaction);
                }}
              />
            </div>,
            document.body,
          )
        : null}
    </>
  );
}
