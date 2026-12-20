// Eight octagon radar axes scored 0..5 from documented evidence per life phase
// (schema 0161). Kept in its own leaf module so search query parsing does not
// pull the full 34 KB src/lib/people.ts bundle into Navbar's SearchBox.

export const OCTAGON_AXES = [
  'education',
  'wealth',
  'position',
  'standing',
  'health',
  'misconduct',
  'social',
  'economic',
] as const;

export type OctagonAxis = (typeof OCTAGON_AXES)[number];
