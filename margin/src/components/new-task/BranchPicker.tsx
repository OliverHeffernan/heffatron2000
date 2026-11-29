import { GitBranch } from "lucide-react";
import type { CheckoutMode } from "../../hooks/useProjectBranches";
import type { ProjectBranch } from "../../lib/types";
import { SearchSelect } from "../search-select/SearchSelect";

interface BranchPickerProps {
  branches: ProjectBranch[];
  branchRef: string;
  setBranchRef: (ref: string) => void;
  checkoutMode: CheckoutMode;
  setCheckoutMode: (mode: CheckoutMode) => void;
  loading: boolean;
  error: string;
  disabled: boolean;
}

function describe(branch: ProjectBranch) {
  if (branch.checkoutPath) return `Existing checkout · ${branch.checkoutPath}`;
  if (branch.ref.startsWith("refs/remotes/")) return "Remote-tracking branch · available locally";
  return "Local branch · no existing checkout";
}

/** Chooses the branch a new thread starts from, and whether it gets a new worktree or
 *  works in the branch's existing checkout. */
export function BranchPicker(props: BranchPickerProps) {
  const { branches, branchRef, setBranchRef, checkoutMode, setCheckoutMode, loading, error } =
    props;
  const chosen = branches.find((branch) => branch.ref === branchRef);
  const options = [
    { value: "", label: "Current HEAD", description: "Start from the project’s current commit" },
    ...branches.map((branch) => ({
      value: branch.ref,
      label: branch.name,
      description: describe(branch),
    })),
  ];
  const placeholder = loading
    ? "Reading branches…"
    : error
      ? "Branches unavailable"
      : "Search branches…";
  const checkout = (
    <div className="checkout-toggle" role="group" aria-label="Checkout">
      <button
        type="button"
        aria-pressed={checkoutMode === "new"}
        onClick={() => setCheckoutMode("new")}
      >
        New worktree
      </button>
      <button
        type="button"
        aria-pressed={checkoutMode === "reuse"}
        disabled={!chosen?.checkoutPath}
        onClick={() => setCheckoutMode("reuse")}
      >
        Last checkout
      </button>
    </div>
  );
  return (
    <SearchSelect
      label="Branch and checkout"
      icon={<GitBranch size={14} aria-hidden="true" />}
      detail={checkoutMode === "reuse" ? "Last checkout" : "New worktree"}
      value={branchRef}
      options={options}
      onChange={(value) => {
        setBranchRef(value);
        setCheckoutMode("new");
      }}
      disabled={props.disabled || loading || !!error}
      placeholder={placeholder}
      footer={checkout}
    />
  );
}
