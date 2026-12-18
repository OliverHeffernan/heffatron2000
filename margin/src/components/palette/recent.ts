import { getPreference, preference, setPreference } from "../../lib/preferences";

const kept = 60;
const strings = (value: unknown) =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];
/** Recently used palette items, shared by every device. */
const recent = preference<string[]>({
  key: "palette.recent",
  shared: true,
  fallback: [],
  legacy: { key: "ht2.palette.recent", read: (raw) => strings(JSON.parse(raw)) },
});

/** Paths of recently used palette items, most recent first, such as "theme/ocean". */
export function recentItems(): string[] {
  return strings(getPreference(recent));
}

export function markUsed(path: string) {
  setPreference(recent, [path, ...recentItems().filter((item) => item !== path)].slice(0, kept));
}
