/** Fuzzy matching for the palette: every query character must appear in order. Matches
 *  at the start of words, in runs, and early in the text score higher. */
export interface FuzzyMatch {
  score: number;
  /** Indices in the text of the matched characters, to highlight. */
  indices: number[];
}

const boundary = (text: string, index: number) =>
  index === 0 || /[\s\-_/.:›]/.test(text[index - 1]) || (/[a-z]/.test(text[index - 1]) && /[A-Z]/.test(text[index]));

export function fuzzyMatch(query: string, text: string): FuzzyMatch | null {
  const needle = query.replace(/\s+/g, " ").trim().toLowerCase();
  if (!needle) return { score: 0, indices: [] };
  const lower = text.toLowerCase();
  // A plain substring is the best kind of match.
  const at = lower.indexOf(needle);
  if (at >= 0) {
    const indices = Array.from({ length: needle.length }, (_, offset) => at + offset);
    return { score: 100 + (boundary(text, at) ? 40 : 0) - at * 0.5 - text.length * 0.05, indices };
  }
  const indices: number[] = [];
  let score = 0;
  let from = 0;
  let previous = -2;
  for (const char of needle) {
    if (char === " ") continue;
    // Continue a run if the next character matches, else prefer the next word start
    // holding this character, else its next occurrence.
    const next = lower.indexOf(char, from);
    if (next < 0) return null;
    let index = next;
    if (next !== previous + 1) {
      for (let scan = next; scan >= 0; scan = lower.indexOf(char, scan + 1)) {
        if (boundary(text, scan)) {
          index = scan;
          break;
        }
      }
    }
    score += index === previous + 1 ? 6 : boundary(text, index) ? 8 : 1;
    score -= Math.min(index - from, 10) * 0.2;
    indices.push(index);
    previous = index;
    from = index + 1;
  }
  return { score: score - text.length * 0.05, indices };
}
