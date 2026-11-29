import { CircleAlert } from "lucide-react";

/** init.lua failed to run; the app keeps using the last config that worked. */
export function ConfigError({ error }: { error: string }) {
  return (
    <div className="banner error" role="alert">
      <CircleAlert size={16} />
      <span>init.lua: {error} · the last working config is still active.</span>
    </div>
  );
}
