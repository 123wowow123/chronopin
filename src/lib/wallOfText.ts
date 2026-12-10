// Prediction-market summaries are refreshed twice a day, and a paragraph appended each
// time made them unreadable (owner, 2026-12-09, pins 21642 and 1950). This is the check
// the jobs' pin edits pass: a summary may not gain long blocks or grow past the cap.

const MAX_BLOCK = 450;
const MAX_TOTAL = 3000;

const text = (html: string) => html.replace(/<[^>]*>/g, '').replace(/&[a-z#0-9]+;/gi, ' ').trim();

// Paragraphs, bullets and any loose text between them, tables aside.
function longBlocks(html: string): number {
  return html
    .replace(/<table[\s\S]*?<\/table>/gi, '\n')
    .split(/<\/?(?:p|li|ul|ol|h3|h4|blockquote)\b[^>]*>|\n/i)
    .filter((block) => text(block).length > MAX_BLOCK).length;
}

// Why an edit of a market pin's summary reads as a wall of text, or null when it is fine.
// A summary that was already long may be edited, as long as it gets no worse.
export function wallOfText(before: string | null | undefined, after: string | null | undefined): string | null {
  const was = before ?? '';
  const now = after ?? '';
  const problem =
    longBlocks(now) > longBlocks(was)
      ? `a paragraph or bullet is over ${MAX_BLOCK} characters`
      : text(now).length > MAX_TOTAL && text(now).length > text(was).length
        ? `the summary is over ${MAX_TOTAL} characters`
        : null;
  return problem
    ? `Wall of text: ${problem}. Rewrite the whole summary instead of appending: one lead sentence, a table of readings (one short row per date), a table of the latest odds only, then short bullets (.agents/skills/prediction-market-pins/SKILL.md).`
    : null;
}
