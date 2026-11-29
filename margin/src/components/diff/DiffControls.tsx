import { RefreshCw } from "lucide-react";
import type { DiffView } from "../../lib/diff";
import type { Branch } from "../../lib/types";
import { SearchSelect } from "../search-select/SearchSelect";

export type DiffSource = "live" | "saved";

interface DiffControlsProps {
  source: DiffSource;
  setSource: (source: DiffSource) => void;
  view: DiffView;
  setView: (view: DiffView) => void;
  branches: Branch[];
  base: string;
  setBase: (ref: string) => void;
  refsLoaded: boolean;
  branchError: string;
  pending: boolean;
  refresh: () => void;
}

function branchPlaceholder(refsLoaded: boolean, branchError: string, count: number) {
  if (!refsLoaded) return branchError ? "Branch refs unavailable" : "Loading branch refs…";
  return count ? "Search branches…" : "No branch refs available";
}

/** The full diff's source, comparison branch, refresh button and layout toggle. */
export function DiffControls(props: DiffControlsProps) {
  const { source, setSource, view, setView, branches, base, setBase } = props;
  const { refsLoaded, branchError, pending, refresh } = props;
  const ready = refsLoaded && branches.length > 0;
  const options = refsLoaded
    ? branches.map((branch) => ({ value: branch.ref, label: branch.name }))
    : [];
  return (
    <div className="diff-controls">
      <label>
        Source
        <select
          aria-label="Diff source"
          value={source}
          onChange={(event) => setSource(event.target.value as DiffSource)}
        >
          <option value="live">Worktree comparison</option>
          <option value="saved">Latest saved review</option>
        </select>
      </label>
      {source === "live" && (
        <>
          <SearchSelect
            label="Compare against"
            disabled={!ready}
            value={ready ? base : ""}
            options={options}
            onChange={setBase}
            placeholder={branchPlaceholder(refsLoaded, branchError, branches.length)}
          />
          <button disabled={pending} onClick={refresh}>
            <RefreshCw size={12} />
            Refresh comparison
          </button>
        </>
      )}
      <div className="diff-view-toggle" role="group" aria-label="Diff layout">
        <button aria-pressed={view === "split"} onClick={() => setView("split")}>
          Side by side
        </button>
        <button aria-pressed={view === "unified"} onClick={() => setView("unified")}>
          Unified
        </button>
      </div>
    </div>
  );
}
