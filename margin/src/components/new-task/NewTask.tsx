import { useEffect, useState, type FormEvent, type KeyboardEvent } from "react";
import { ArrowUp, Bot, Cpu, LoaderCircle } from "lucide-react";
import { useModelOptions } from "../../hooks/useModelOptions";
import { useProjectBranches } from "../../hooks/useProjectBranches";
import { api, desktop } from "../../lib/api";
import { errorText } from "../../lib/format";
import { useHarnesses } from "../../lib/harnesses";
import type { Task } from "../../lib/types";
import { Modal } from "../Modal";
import { SearchSelect } from "../search-select/SearchSelect";
import { BranchPicker } from "./BranchPicker";
import { LoadError } from "./LoadError";
import { ProjectPicker } from "./ProjectPicker";

interface NewTaskProps {
  /** From `ht2`: "" chooses no project; null uses the most recent project. */
  initialProject?: string | null;
  initialPrompt?: string;
  /** From `ht2`: preselect this branch ref's existing checkout once branches load. */
  initialBranch?: string | null;
  close: () => void;
  created: (task: Task) => void;
  tasks: Task[];
  /** Default model for defaultHarness only. */
  defaultModel: string | null;
  defaultHarness: string;
}

/** Models used before with an agent, starting with its configured default. */
function recentModels(tasks: Task[], harness: string, defaultModel: string | null) {
  const used = tasks.filter((task) => task.harness === harness).map((task) => task.model);
  return [...new Set([defaultModel, ...used].filter((model): model is string => !!model))];
}

/** "xhigh" reads as "Extra high"; other levels are capitalised. */
function effortLabel(effort: string) {
  return effort === "xhigh" ? "Extra high" : effort.charAt(0).toUpperCase() + effort.slice(1);
}

/** Enter (or Cmd/Ctrl+Enter from any field) starts the task; Shift+Enter adds a newline. */
function submitOnEnter(event: KeyboardEvent<HTMLFormElement>, busy: boolean) {
  if (event.defaultPrevented || event.nativeEvent.isComposing) return;
  const field = event.target instanceof HTMLTextAreaElement || event.metaKey || event.ctrlKey;
  if (event.key !== "Enter" || event.shiftKey || !field) return;
  event.preventDefault();
  if (!event.repeat && !busy) event.currentTarget.requestSubmit();
}

/** The prompt-first popup that starts a thread, with project, branch, agent and model below. */
export function NewTask(props: NewTaskProps) {
  const { close, created, tasks, defaultModel, defaultHarness } = props;
  const { initialProject = null, initialPrompt = "", initialBranch = null } = props;
  const projects = [...new Set(tasks.map((task) => task.repoPath).filter(Boolean))];
  const fallbackPath = projects[0] ?? (desktop ? "" : "/demo/my-project");
  const { harnesses, error: harnessError } = useHarnesses();
  const [harness, setHarness] = useState(defaultHarness);
  const [model, setModel] = useState(defaultModel ?? "");
  const [effort, setEffort] = useState("");
  const [path, setPath] = useState(initialProject || fallbackPath);
  const [noProject, setNoProject] = useState(initialProject === "");
  const [prompt, setPrompt] = useState(initialPrompt);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [newTask, setNewTask] = useState<Task | null>(null);
  const [promptSent, setPromptSent] = useState(false);
  const branches = useProjectBranches(path, noProject, initialBranch);
  const recent = recentModels(tasks, harness, harness === defaultHarness ? defaultModel : null);
  const models = useModelOptions(harness, recent);
  // "CLI default" runs the model the CLI marks as its default.
  const modelOption = models.models.find((option) =>
    model ? option.id === model : option.isDefault,
  );
  const efforts = modelOption?.efforts ?? [];
  // A level chosen for another model falls back to the default rather than being sent.
  const chosenEffort = efforts.includes(effort) ? effort : "";
  // Like the branch picker's checkout toggle: the level sits under the models.
  const reasoning = efforts.length > 0 && (
    <div className="checkout-toggle reasoning-toggle" role="group" aria-label="Reasoning">
      {["", ...efforts].map((value) => (
        <button
          key={value}
          type="button"
          aria-pressed={chosenEffort === value}
          title={
            value || !modelOption?.defaultEffort
              ? undefined
              : `The model's default: ${effortLabel(modelOption.defaultEffort)}`
          }
          onClick={() => setEffort(value)}
        >
          {value ? effortLabel(value) : "Default"}
        </button>
      ))}
    </div>
  );

  function chooseHarness(next: string) {
    setHarness(next);
    setModel(next === defaultHarness ? (defaultModel ?? "") : "");
  }
  useEffect(() => {
    // Fall back to the first available harness if the saved default is no longer offered.
    if (harnesses.length && !harnesses.some((item) => item.id === harness)) {
      chooseHarness(harnesses[0].id);
    }
  }, [harnesses]);

  const chosenBranch = branches.branches.find((branch) => branch.ref === branches.branchRef);
  const reuseUnavailable = branches.checkoutMode === "reuse" && !chosenBranch?.checkoutPath;
  const projectBlocked =
    !noProject && (!path.trim() || branches.loading || reuseUnavailable || !!branches.error);
  const locked = !!newTask || busy;

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy || !prompt.trim() || projectBlocked) return;
    setBusy(true);
    setError(null);
    try {
      const title = prompt.trim().split(/\r?\n/, 1)[0].slice(0, 64);
      const { branchRef, checkoutMode } = branches;
      const options = !noProject && branchRef ? { branchRef, checkoutMode } : undefined;
      const project = noProject ? "" : path.trim();
      // A retry reuses the thread created by a failed attempt instead of making another.
      const task =
        newTask ??
        (await api.createTask(
          project,
          title,
          model.trim() || null,
          options,
          harness || undefined,
          chosenEffort || null,
        ));
      setNewTask(task);
      if (!promptSent) {
        await api.sendMessage(task.id, prompt.trim());
        setPromptSent(true);
      }
      created(await api.refreshTask(task.id));
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  }

  function dismiss() {
    if (busy) return;
    if (newTask) created(newTask);
    else close();
  }

  const sendLabel = newTask ? "Retry prompt" : desktop ? "Start task" : "Start demo task";
  return (
    <Modal title="Start a task" className="new-task-dialog" minimal close={dismiss}>
      <form
        className="task-prompt-form"
        onSubmit={submit}
        onKeyDown={(event) => submitOnEnter(event, busy)}
      >
        <label className="task-prompt-label">
          <span className="sr-only">Prompt</span>
          <textarea
            autoFocus
            required
            rows={7}
            value={prompt}
            disabled={busy}
            onChange={(event) => setPrompt(event.target.value)}
            placeholder="Describe a change, ask a question, or explain what you want to build…"
          />
        </label>
        {error && (
          <div role="alert" className="banner error">
            {error}
            {newTask && " Your task was created. Retry sending the prompt or open the task below."}
          </div>
        )}
        <div className="task-prompt-toolbar">
          <ProjectPicker
            projects={projects}
            path={path}
            noProject={noProject}
            choose={(value) => {
              setNoProject(value === null);
              if (value !== null) setPath(value);
            }}
            disabled={locked}
            setBusy={setBusy}
            setError={setError}
          />
          {!noProject && <BranchPicker {...branches} disabled={locked || !path.trim()} />}
          <span className="toolbar-spacer" />
          <SearchSelect
            label="Agent"
            icon={<Bot size={14} aria-hidden="true" />}
            value={harness}
            options={harnesses.map((item) => ({ value: item.id, label: item.name }))}
            onChange={chooseHarness}
            disabled={locked || !harnesses.length}
            placeholder={harnessError ? "Agents unavailable" : "Loading agents…"}
          />
          <SearchSelect
            label="Model"
            icon={<Cpu size={14} aria-hidden="true" />}
            value={model}
            options={models.options}
            onChange={setModel}
            disabled={locked}
            detail={chosenEffort ? effortLabel(chosenEffort) : undefined}
            footer={reasoning || undefined}
          />
          <button
            className="primary task-send"
            aria-label={sendLabel}
            title={newTask ? "Retry prompt" : "Start task"}
            disabled={busy || !prompt.trim() || projectBlocked}
            type="submit"
          >
            {busy ? <LoaderCircle className="spin" size={15} /> : <ArrowUp size={15} />}
          </button>
        </div>
        {branches.error && !noProject && (
          <LoadError
            blocking
            message={`Could not read branches: ${branches.error}`}
            retry={{ label: "Retry branches", run: branches.retry }}
          />
        )}
        {harnessError && <LoadError blocking message={`Could not list agents: ${harnessError}`} />}
        {models.error && (
          <LoadError
            message={`Could not load models: ${models.error}. CLI default and previously configured choices remain available.`}
            retry={{ label: "Retry models", run: models.retry }}
          />
        )}
        <div className="task-prompt-footnote">
          {!desktop && <span>Browser demo · no model or local files connected</span>}
        </div>
        {newTask && (
          <button
            type="button"
            className="text-button"
            disabled={busy}
            onClick={() => created(newTask)}
          >
            Open task without resending
          </button>
        )}
      </form>
    </Modal>
  );
}
