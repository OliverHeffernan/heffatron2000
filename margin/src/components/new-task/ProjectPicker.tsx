import { FileText, Folder, FolderOpen } from "lucide-react";
import { api, desktop } from "../../lib/api";
import { errorText } from "../../lib/format";
import { SearchSelect } from "../search-select/SearchSelect";

/** The picker's value for "no project"; a NUL cannot appear in a real path. */
const noProjectValue = "\u0000no-project";

interface ProjectPickerProps {
  /** Projects of earlier threads, most recent first. */
  projects: string[];
  path: string;
  noProject: boolean;
  choose: (path: string | null) => void;
  disabled: boolean;
  setBusy: (busy: boolean) => void;
  setError: (error: string) => void;
}

function folderName(path: string) {
  return path.split(/[\\/]/).filter(Boolean).at(-1) || path;
}

/** Chooses the Git project for a new thread, or a private scratch folder (`choose(null)`). */
export function ProjectPicker(props: ProjectPickerProps) {
  const { projects, path, noProject, choose, disabled, setBusy, setError } = props;
  const known = [...new Set([...projects, path.trim()].filter(Boolean))];
  const options = [
    ...known.map((project) => ({
      value: project,
      label: folderName(project),
      description: project,
    })),
    {
      value: noProjectValue,
      label: "No project",
      description: "Private scratch folder · no Git branch, reviews or diffs",
    },
  ];
  function browse() {
    setBusy(true);
    void api
      .pickProject()
      .then((value) => {
        if (value) choose(value);
      })
      .catch((failure) => setError(errorText(failure)))
      .finally(() => setBusy(false));
  }
  const icon = noProject ? (
    <FileText size={14} aria-hidden="true" />
  ) : (
    <Folder size={14} aria-hidden="true" />
  );
  const browseButton = desktop && (
    <button
      type="button"
      className="quiet search-select-action"
      disabled={disabled}
      onClick={browse}
    >
      <FolderOpen size={14} />
      Choose another folder…
    </button>
  );
  return (
    <SearchSelect
      label="Project"
      icon={icon}
      value={noProject ? noProjectValue : path.trim()}
      options={options}
      onChange={(value) => choose(value === noProjectValue ? null : value)}
      disabled={disabled}
      placeholder="Choose project"
      footer={browseButton}
    />
  );
}
