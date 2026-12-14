import { notify } from "../../lib/notifications";

let next = 0;

/** Shows a short message in the notification corner (heffatron.notifications): errors stay
 *  for ten seconds or until dismissed, anything else for four. */
export function toast(text: string, kind: "error" | "info" = "info") {
  notify({
    id: `toast-${++next}`,
    title: text,
    tone: kind,
    timeout: kind === "error" ? 10_000 : 4_000,
  });
}
