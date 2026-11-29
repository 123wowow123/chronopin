// What competitorPicturesGather.ts keeps per name in <dir>/found.json.
export type Candidate = { image: string; page: string; title: string; score: number };
export type Found = { name: string; maker: string | null; file?: string; whole?: boolean; source?: string; page?: string; title?: string; q?: string; candidates: Candidate[] };
