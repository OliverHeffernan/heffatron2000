import { Archive } from "lucide-react";

/** Above an archived thread, which cannot run turns until it is restored. */
export function ArchivedNotice({ restore }: { restore: () => void }) {
  return (
    <div className="banner archived-notice">
      <Archive size={14} />
      <span>Archived thread · restore to send messages or capture a review.</span>
      <button onClick={restore}>Restore thread</button>
    </div>
  );
}
