// Asks the timeline on screen to scroll to a pin without reopening. Given the
// pins of one day, it goes to whichever card sits highest, and says which
// through onShown. False when no timeline is there to take it (the map, a
// search): pages kept hidden have their effects stopped, so they do not answer.
const EVENT = 'chronopin:reveal-pin';

export type Reveal = { ids: number[]; onShown: (pinId: number) => void };

export function revealPin(reveal: Reveal): boolean {
  return !window.dispatchEvent(new CustomEvent<Reveal>(EVENT, { cancelable: true, detail: reveal }));
}

export function onRevealPin(listener: (reveal: Reveal) => void) {
  const take = (event: Event) => {
    event.preventDefault();
    listener((event as CustomEvent<Reveal>).detail);
  };
  window.addEventListener(EVENT, take);
  return () => window.removeEventListener(EVENT, take);
}
