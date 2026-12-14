const key = "ht2.palette.recent";
const kept = 60;

/** Paths of recently used palette items, most recent first, such as "theme/ocean". */
export function recentItems(): string[] {
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(saved) ? saved.filter((item) => typeof item === "string") : [];
  } catch {
    return [];
  }
}

export function markUsed(path: string) {
  try {
    const next = [path, ...recentItems().filter((item) => item !== path)].slice(0, kept);
    localStorage.setItem(key, JSON.stringify(next));
  } catch {
    /* Ranking by recent use is only a convenience. */
  }
}
